//! Cardinal's Sample Galaxy light pipeline, kept independent of baked DAW artwork.
//!
//! The copied shader sources retain their original equations and uniform ABI.
//! This is a visual workspace: its continuous field and stars never relight the
//! persistent gem artwork or the retained paused-game image.
use super::*;
use crate::workstation::sample_galaxy::Particle;

const UNIFORM_BYTES: u64 = 1888;
const MODEL: &str = include_str!("../Procedures/Shaders/SampleGalaxy/SampleGalaxyModel.wgsl");
const FULLSCREEN: &str = include_str!("../Procedures/Shaders/SampleGalaxy/SampleGalaxyFullscreen.vert.wgsl");
const VOLUME: &str = include_str!("../Procedures/Shaders/SampleGalaxy/SampleGalaxyVolume.frag.wgsl");
const PARTICLE_VERTEX: &str = include_str!("../Procedures/Shaders/SampleGalaxy/SampleGalaxyParticle.vert.wgsl");
const PARTICLE_FRAGMENT: &str = include_str!("../Procedures/Shaders/SampleGalaxy/SampleGalaxyParticle.frag.wgsl");
const COMPOSITE: &str = include_str!("../Procedures/Shaders/SampleGalaxy/SampleGalaxyComposite.frag.wgsl");

pub(super) struct RenderFrame<'a> {
    pub size: [f32; 2],
    /// Yaw, pitch, camera distance in the original galaxy coordinate system.
    pub camera: [f32; 3],
    pub rotation: f32,
    pub time: f32,
    pub offset: [f32; 2],
    pub old_light: [f32; 3],
    pub young_light: [f32; 3],
    pub ambient: &'a [Particle],
    pub samples: &'a [Particle],
}

fn uniform_data(frame: &RenderFrame<'_>, time: f32, offset: [f32; 2]) -> [f32; 472] {
    let mut data = [0.; 472];
    data[68..71].copy_from_slice(&frame.old_light);
    data[72..75].copy_from_slice(&frame.young_light);
    data[76..80].copy_from_slice(&[time, frame.camera[0], frame.camera[1], frame.camera[2]]);
    data[80..84].copy_from_slice(&[frame.size[0], frame.size[1], offset[0], offset[1]]);
    data[84..87].copy_from_slice(&[frame.rotation, 1., 1.]);
    data[91] = 0.62; // Original SampleGalaxyDustStrength.
    data[95] = 1.; // Original SampleGalaxyBulgeSize.
    data
}

fn target_size(size: [f32; 2]) -> [u32; 2] {
    let scale = (1600. / size[0].max(size[1])).min(1.);
    [
        (size[0] * scale).ceil().max(2.) as u32,
        (size[1] * scale).ceil().max(2.) as u32,
    ]
}

pub(super) struct Renderer {
    api: &'static Api,
    device: WGPUDevice,
    layout: WGPUBindGroupLayout,
    sampled_layout: WGPUBindGroupLayout,
    pipeline_layout: WGPUPipelineLayout,
    sampled_pipeline_layout: WGPUPipelineLayout,
    shaders: [WGPUShaderModule; 5],
    volume_pipeline: WGPURenderPipeline,
    copy_pipeline: WGPURenderPipeline,
    particle_pipeline: WGPURenderPipeline,
    display_pipeline: WGPURenderPipeline,
    uniforms: [WGPUBuffer; 4],
    volume_group: WGPUBindGroup,
    particle_group: WGPUBindGroup,
    copy_group: WGPUBindGroup,
    display_group: WGPUBindGroup,
    sampler: WGPUSampler,
    quad: WGPUBuffer,
    ambient: WGPUBuffer,
    ambient_capacity: usize,
    ambient_cache: Vec<Particle>,
    samples: WGPUBuffer,
    sample_capacity: usize,
    sample_count: u32,
    targets: [WGPUTexture; 2],
    views: [WGPUTextureView; 2],
    size: [u32; 2],
    logical_size: [f32; 2],
    prepared: bool,
}

impl Renderer {
    pub(super) unsafe fn new(api: &'static Api, device: WGPUDevice, format: WGPUTextureFormat) -> Result<Self, String> {
        // The reference composite already performs the linear-to-sRGB encoding.
        // A second hardware conversion would brighten the entire galaxy.
        if !matches!(format, WGPUTextureFormat_BGRA8Unorm | WGPUTextureFormat_RGBA8Unorm) {
            return Err("Sample Galaxy requires the existing unorm display target".into());
        }
        let mut r = Self {
            api, device, layout: ptr::null_mut(), sampled_layout: ptr::null_mut(),
            pipeline_layout: ptr::null_mut(), sampled_pipeline_layout: ptr::null_mut(),
            shaders: [ptr::null_mut(); 5], volume_pipeline: ptr::null_mut(),
            copy_pipeline: ptr::null_mut(), particle_pipeline: ptr::null_mut(), display_pipeline: ptr::null_mut(),
            uniforms: [ptr::null_mut(); 4], volume_group: ptr::null_mut(), particle_group: ptr::null_mut(),
            copy_group: ptr::null_mut(), display_group: ptr::null_mut(), sampler: ptr::null_mut(),
            quad: ptr::null_mut(), ambient: ptr::null_mut(), ambient_capacity: 0, ambient_cache: Vec::new(),
            samples: ptr::null_mut(), sample_capacity: 0, sample_count: 0,
            targets: [ptr::null_mut(); 2], views: [ptr::null_mut(); 2], size: [0; 2], logical_size: [1.; 2], prepared: false,
        };
        let uniform_entry = WGPUBindGroupLayoutEntry {
            binding: 0, visibility: WGPUShaderStage_Vertex | WGPUShaderStage_Fragment,
            buffer: WGPUBufferBindingLayout { type_: WGPUBufferBindingType_Uniform, minBindingSize: UNIFORM_BYTES, ..Default::default() },
            ..Default::default()
        };
        r.layout = (api.wgpuDeviceCreateBindGroupLayout)(device, &WGPUBindGroupLayoutDescriptor {
            entryCount: 1, entries: &uniform_entry, ..Default::default()
        });
        let sampled_entries = [uniform_entry,
            WGPUBindGroupLayoutEntry { binding: 1, visibility: WGPUShaderStage_Fragment,
                sampler: WGPUSamplerBindingLayout { type_: WGPUSamplerBindingType_Filtering, ..Default::default() }, ..Default::default() },
            WGPUBindGroupLayoutEntry { binding: 2, visibility: WGPUShaderStage_Fragment,
                texture: WGPUTextureBindingLayout { sampleType: WGPUTextureSampleType_Float, viewDimension: WGPUTextureViewDimension_2D, ..Default::default() }, ..Default::default() },
        ];
        r.sampled_layout = (api.wgpuDeviceCreateBindGroupLayout)(device, &WGPUBindGroupLayoutDescriptor {
            entryCount: sampled_entries.len(), entries: sampled_entries.as_ptr(), ..Default::default()
        });
        r.pipeline_layout = (api.wgpuDeviceCreatePipelineLayout)(device, &WGPUPipelineLayoutDescriptor {
            bindGroupLayoutCount: 1, bindGroupLayouts: &r.layout, ..Default::default()
        });
        r.sampled_pipeline_layout = (api.wgpuDeviceCreatePipelineLayout)(device, &WGPUPipelineLayoutDescriptor {
            bindGroupLayoutCount: 1, bindGroupLayouts: &r.sampled_layout, ..Default::default()
        });
        for uniform in &mut r.uniforms {
            *uniform = (api.wgpuDeviceCreateBuffer)(device, &WGPUBufferDescriptor {
                size: UNIFORM_BYTES, usage: WGPUBufferUsage_Uniform | WGPUBufferUsage_CopyDst, ..Default::default()
            });
        }
        r.volume_group = r.uniform_group(r.uniforms[0]);
        r.particle_group = r.uniform_group(r.uniforms[2]);
        r.sampler = (api.wgpuDeviceCreateSampler)(device, &WGPUSamplerDescriptor {
            addressModeU: WGPUAddressMode_ClampToEdge, addressModeV: WGPUAddressMode_ClampToEdge,
            addressModeW: WGPUAddressMode_ClampToEdge, magFilter: WGPUFilterMode_Linear,
            minFilter: WGPUFilterMode_Linear, mipmapFilter: WGPUMipmapFilterMode_Nearest,
            lodMaxClamp: 1., maxAnisotropy: 1, ..Default::default()
        });
        for (i, source) in [FULLSCREEN.to_owned(), format!("{MODEL}\n{VOLUME}"),
            format!("{MODEL}\n{PARTICLE_VERTEX}"), format!("{MODEL}\n{PARTICLE_FRAGMENT}"),
            format!("{MODEL}\n{COMPOSITE}")].iter().enumerate() {
            let code = WGPUShaderSourceWGSL { chain: WGPUChainedStruct { next: ptr::null(), sType: WGPUSType_ShaderSourceWGSL }, code: view(source) };
            r.shaders[i] = (api.wgpuDeviceCreateShaderModule)(device, &WGPUShaderModuleDescriptor {
                nextInChain: &code.chain, label: view("Cardinal Sample Galaxy unchanged WGSL"), ..Default::default()
            });
        }
        r.volume_pipeline = r.pipeline(r.shaders[0], r.shaders[1], r.pipeline_layout, WGPUTextureFormat_RGBA16Float, false, false);
        r.copy_pipeline = r.pipeline(r.shaders[0], r.shaders[4], r.sampled_pipeline_layout, WGPUTextureFormat_RGBA16Float, false, false);
        r.particle_pipeline = r.pipeline(r.shaders[2], r.shaders[3], r.pipeline_layout, WGPUTextureFormat_RGBA16Float, true, false);
        r.display_pipeline = r.pipeline(r.shaders[0], r.shaders[4], r.sampled_pipeline_layout, format, false, true);
        r.quad = (api.wgpuDeviceCreateBuffer)(device, &WGPUBufferDescriptor {
            size: 48, usage: WGPUBufferUsage_Vertex | WGPUBufferUsage_CopyDst, ..Default::default()
        });
        if r.layout.is_null() || r.sampled_layout.is_null() || r.pipeline_layout.is_null()
            || r.sampled_pipeline_layout.is_null() || r.uniforms.iter().any(|b| b.is_null())
            || r.shaders.iter().any(|s| s.is_null()) || r.volume_group.is_null() || r.particle_group.is_null()
            || r.sampler.is_null() || r.quad.is_null() || [r.volume_pipeline,r.copy_pipeline,r.particle_pipeline,r.display_pipeline].iter().any(|p|p.is_null()) {
            return Err("Sample Galaxy GPU resources could not be created".into());
        }
        check_errors()?;
        Ok(r)
    }

    unsafe fn uniform_group(&self, buffer: WGPUBuffer) -> WGPUBindGroup {
        let entry = WGPUBindGroupEntry { binding: 0, buffer, size: UNIFORM_BYTES, ..Default::default() };
        (self.api.wgpuDeviceCreateBindGroup)(self.device, &WGPUBindGroupDescriptor {
            layout: self.layout, entryCount: 1, entries: &entry, ..Default::default()
        })
    }

    unsafe fn sampled_group(&self, buffer: WGPUBuffer, texture: WGPUTextureView) -> WGPUBindGroup {
        let entries = [WGPUBindGroupEntry { binding: 0, buffer, size: UNIFORM_BYTES, ..Default::default() },
            WGPUBindGroupEntry { binding: 1, sampler: self.sampler, ..Default::default() },
            WGPUBindGroupEntry { binding: 2, textureView: texture, ..Default::default() }];
        (self.api.wgpuDeviceCreateBindGroup)(self.device, &WGPUBindGroupDescriptor {
            layout: self.sampled_layout, entryCount: entries.len(), entries: entries.as_ptr(), ..Default::default()
        })
    }

    unsafe fn pipeline(&self, vertex: WGPUShaderModule, fragment: WGPUShaderModule,
        layout: WGPUPipelineLayout, format: WGPUTextureFormat, particles: bool, depth: bool) -> WGPURenderPipeline {
        let corner = WGPUVertexAttribute { format: WGPUVertexFormat_Float32x2, offset: 0, shaderLocation: 0 };
        let attributes = [
            WGPUVertexAttribute { format: WGPUVertexFormat_Float32x3, offset: 0, shaderLocation: 1 },
            WGPUVertexAttribute { format: WGPUVertexFormat_Float32x3, offset: 12, shaderLocation: 2 },
            WGPUVertexAttribute { format: WGPUVertexFormat_Float32x4, offset: 24, shaderLocation: 3 },
            WGPUVertexAttribute { format: WGPUVertexFormat_Float32x4, offset: 40, shaderLocation: 4 },
        ];
        let buffers = [WGPUVertexBufferLayout { arrayStride: 8, stepMode: WGPUVertexStepMode_Vertex,
                attributeCount: 1, attributes: &corner },
            WGPUVertexBufferLayout { arrayStride: 56, stepMode: WGPUVertexStepMode_Instance,
                attributeCount: attributes.len(), attributes: attributes.as_ptr() }];
        let blend = WGPUBlendState {
            color: WGPUBlendComponent { operation: WGPUBlendOperation_Add, srcFactor: WGPUBlendFactor_SrcAlpha, dstFactor: WGPUBlendFactor_One },
            alpha: WGPUBlendComponent { operation: WGPUBlendOperation_Add, srcFactor: WGPUBlendFactor_One, dstFactor: WGPUBlendFactor_One },
        };
        let target = WGPUColorTargetState { format, blend: if particles { &blend } else { ptr::null() }, writeMask: WGPUColorWriteMask_All, ..Default::default() };
        let fragment = WGPUFragmentState { module: fragment, entryPoint: view("fs_main"), targetCount: 1, targets: &target, ..Default::default() };
        let depth_state = WGPUDepthStencilState { format: WGPUTextureFormat_Depth32Float,
            depthWriteEnabled: WGPUOptionalBool_False, depthCompare: WGPUCompareFunction_Always, ..Default::default() };
        (self.api.wgpuDeviceCreateRenderPipeline)(self.device, &WGPURenderPipelineDescriptor {
            label: view("Cardinal Sample Galaxy light pass"), layout,
            vertex: WGPUVertexState { module: vertex, entryPoint: view("vs_main"), bufferCount: if particles { 2 } else { 1 }, buffers: buffers.as_ptr(), ..Default::default() },
            fragment: &fragment, depthStencil: if depth { &depth_state } else { ptr::null() },
            primitive: WGPUPrimitiveState { topology: WGPUPrimitiveTopology_TriangleList, frontFace: WGPUFrontFace_CCW, cullMode: WGPUCullMode_None, ..Default::default() },
            multisample: WGPUMultisampleState { count: 1, mask: u32::MAX, ..Default::default() }, ..Default::default()
        })
    }

    unsafe fn resize(&mut self, size: [u32; 2]) -> Result<(), String> {
        if self.size == size { return Ok(()); }
        self.release_targets();
        for i in 0..2 {
            let extent = if i == 0 { [size[0]/2,size[1]/2] } else { size };
            self.targets[i] = (self.api.wgpuDeviceCreateTexture)(self.device, &WGPUTextureDescriptor {
                label: view(if i == 0 { "Sample Galaxy half-resolution volume" } else { "Sample Galaxy linear stellar light" }),
                dimension: WGPUTextureDimension_2D,
                size: WGPUExtent3D { width: extent[0], height: extent[1], depthOrArrayLayers: 1 },
                format: WGPUTextureFormat_RGBA16Float, mipLevelCount: 1, sampleCount: 1,
                usage: WGPUTextureUsage_RenderAttachment | WGPUTextureUsage_TextureBinding, ..Default::default()
            });
            if self.targets[i].is_null() { return Err("Sample Galaxy light target allocation failed".into()); }
            self.views[i] = (self.api.wgpuTextureCreateView)(self.targets[i], ptr::null());
            if self.views[i].is_null() { return Err("Sample Galaxy light target view failed".into()); }
        }
        self.copy_group = self.sampled_group(self.uniforms[1], self.views[0]);
        self.display_group = self.sampled_group(self.uniforms[3], self.views[1]);
        if self.copy_group.is_null() || self.display_group.is_null() { return Err("Sample Galaxy sampled bindings failed".into()); }
        self.size = size;
        Ok(())
    }

    unsafe fn upload_particles(&mut self, queue: WGPUQueue, particles: &[Particle], ambient: bool) -> Result<(), String> {
        let (buffer, capacity) = if ambient { (&mut self.ambient,&mut self.ambient_capacity) } else { (&mut self.samples,&mut self.sample_capacity) };
        let count = particles.len().max(1);
        if count > *capacity {
            if !buffer.is_null() { (self.api.wgpuBufferRelease)(*buffer); }
            *capacity = count.next_power_of_two();
            *buffer = (self.api.wgpuDeviceCreateBuffer)(self.device, &WGPUBufferDescriptor {
                size: (*capacity as u64) * 56, usage: WGPUBufferUsage_Vertex | WGPUBufferUsage_CopyDst, ..Default::default()
            });
            if buffer.is_null() { return Err("Sample Galaxy particle buffer allocation failed".into()); }
        }
        if !particles.is_empty() { (self.api.wgpuQueueWriteBuffer)(queue,*buffer,0,particles.as_ptr().cast(),particles.len()*56); }
        Ok(())
    }

    /// Encodes the reference volume, HDR copy, then ambient/sample light passes.
    /// Must run before opening the parent final render pass.
    pub(super) unsafe fn prepare(&mut self, queue: WGPUQueue, encoder: WGPUCommandEncoder, frame: &RenderFrame<'_>) -> Result<(), String> {
        self.prepared = false;
        if frame.size.iter().chain(frame.camera.iter()).chain([&frame.rotation,&frame.time]).any(|v| !v.is_finite())
            || frame.size.iter().any(|v| *v <= 0.) { return Err("Sample Galaxy camera and viewport must be finite".into()); }
        self.resize(target_size(frame.size))?;
        self.logical_size = frame.size;
        let quad: [f32;12] = [-1.,-1.,1.,-1.,-1.,1.,-1.,1.,1.,-1.,1.,1.];
        (self.api.wgpuQueueWriteBuffer)(queue,self.quad,0,quad.as_ptr().cast(),48);
        if self.ambient_cache != frame.ambient {
            self.upload_particles(queue,frame.ambient,true)?;
            self.ambient_cache = frame.ambient.to_vec();
        }
        self.upload_particles(queue,frame.samples,false)?;
        self.sample_count = u32::try_from(frame.samples.len()).map_err(|_| "Sample Galaxy sample count exceeds draw range")?;
        for (i,(time,offset)) in [(frame.time,[0.;2]),(0.,[0.;2]),(frame.time,[0.;2]),(1.,frame.offset)].into_iter().enumerate() {
            let data=uniform_data(frame,time,offset);
            (self.api.wgpuQueueWriteBuffer)(queue,self.uniforms[i],0,data.as_ptr().cast(),UNIFORM_BYTES as usize);
        }
        let volume=self.begin_pass(encoder,self.views[0])?;
        self.draw_fullscreen(volume,self.volume_pipeline,self.volume_group);
        (self.api.wgpuRenderPassEncoderEnd)(volume); (self.api.wgpuRenderPassEncoderRelease)(volume);
        let light=self.begin_pass(encoder,self.views[1])?;
        self.draw_fullscreen(light,self.copy_pipeline,self.copy_group);
        (self.api.wgpuRenderPassEncoderSetPipeline)(light,self.particle_pipeline);
        (self.api.wgpuRenderPassEncoderSetBindGroup)(light,0,self.particle_group,0,ptr::null());
        (self.api.wgpuRenderPassEncoderSetVertexBuffer)(light,0,self.quad,0,48);
        if !self.ambient_cache.is_empty() {
            (self.api.wgpuRenderPassEncoderSetVertexBuffer)(light,1,self.ambient,0,(self.ambient_capacity*56)as u64);
            (self.api.wgpuRenderPassEncoderDraw)(light,6,self.ambient_cache.len()as u32,0,0);
        }
        if self.sample_count > 0 {
            (self.api.wgpuRenderPassEncoderSetVertexBuffer)(light,1,self.samples,0,(self.sample_capacity*56)as u64);
            (self.api.wgpuRenderPassEncoderDraw)(light,6,self.sample_count,0,0);
        }
        (self.api.wgpuRenderPassEncoderEnd)(light); (self.api.wgpuRenderPassEncoderRelease)(light);
        self.prepared = true;
        Ok(())
    }

    unsafe fn begin_pass(&self, encoder: WGPUCommandEncoder, target: WGPUTextureView) -> Result<WGPURenderPassEncoder,String> {
        let color = WGPURenderPassColorAttachment { view: target, depthSlice: u32::MAX,
            loadOp: WGPULoadOp_Clear, storeOp: WGPUStoreOp_Store,
            clearValue: WGPUColor { r:0.,g:0.,b:0.,a:1. }, ..Default::default() };
        let pass=(self.api.wgpuCommandEncoderBeginRenderPass)(encoder,&WGPURenderPassDescriptor {
            colorAttachmentCount:1,colorAttachments:&color,..Default::default()
        });
        if pass.is_null() { Err("Sample Galaxy light pass failed".into()) } else { Ok(pass) }
    }

    unsafe fn draw_fullscreen(&self, pass: WGPURenderPassEncoder, pipeline: WGPURenderPipeline, group: WGPUBindGroup) {
        (self.api.wgpuRenderPassEncoderSetPipeline)(pass,pipeline);
        (self.api.wgpuRenderPassEncoderSetBindGroup)(pass,0,group,0,ptr::null());
        (self.api.wgpuRenderPassEncoderSetVertexBuffer)(pass,0,self.quad,0,48);
        (self.api.wgpuRenderPassEncoderDraw)(pass,6,1,0,0);
    }

    /// Draw into the parent's Depth32Float pass after its retained backdrop and
    /// before its unchanged gem panels. The parent supplies canvas scissoring.
    pub(super) unsafe fn draw(&self, pass: WGPURenderPassEncoder) {
        if self.prepared { self.draw_fullscreen(pass,self.display_pipeline,self.display_group); }
    }

    /// Reference UI clipping in logical pixels, scaled independently for each
    /// framebuffer axis. WebGPU scissors use a top-left origin on every host.
    pub(super) unsafe fn draw_clipped(&self, pass: WGPURenderPassEncoder, output: [u32; 2], clip: [f32; 4]) {
        if !self.prepared || output.contains(&0) || clip.iter().any(|v| !v.is_finite()) { return; }
        let scale = [output[0] as f32 / self.logical_size[0], output[1] as f32 / self.logical_size[1]];
        let x = (clip[0] * scale[0]).floor().clamp(0.,output[0] as f32) as u32;
        let y = (clip[1] * scale[1]).floor().clamp(0.,output[1] as f32) as u32;
        let right = ((clip[0] + clip[2].max(0.)) * scale[0]).ceil().clamp(0.,output[0] as f32) as u32;
        let bottom = ((clip[1] + clip[3].max(0.)) * scale[1]).ceil().clamp(0.,output[1] as f32) as u32;
        if right > x && bottom > y {
            (self.api.wgpuRenderPassEncoderSetScissorRect)(pass,x,y,right-x,bottom-y);
            self.draw(pass);
        }
        (self.api.wgpuRenderPassEncoderSetScissorRect)(pass,0,0,output[0],output[1]);
    }

    unsafe fn release_targets(&mut self) {
        for group in [&mut self.copy_group,&mut self.display_group] {
            if !group.is_null() { (self.api.wgpuBindGroupRelease)(*group); *group=ptr::null_mut(); }
        }
        for v in &mut self.views { if !v.is_null() { (self.api.wgpuTextureViewRelease)(*v); *v=ptr::null_mut(); } }
        for t in &mut self.targets { if !t.is_null() { (self.api.wgpuTextureRelease)(*t); *t=ptr::null_mut(); } }
        self.size=[0;2];
    }
}

impl Drop for Renderer {
    fn drop(&mut self) { unsafe {
        self.release_targets();
        let a=self.api;
        for p in [self.volume_pipeline,self.copy_pipeline,self.particle_pipeline,self.display_pipeline] { if !p.is_null() { (a.wgpuRenderPipelineRelease)(p); } }
        for g in [self.volume_group,self.particle_group] { if !g.is_null() { (a.wgpuBindGroupRelease)(g); } }
        for b in self.uniforms.into_iter().chain([self.quad,self.ambient,self.samples]) { if !b.is_null() { (a.wgpuBufferRelease)(b); } }
        for s in self.shaders { if !s.is_null() { (a.wgpuShaderModuleRelease)(s); } }
        if !self.sampler.is_null() { (a.wgpuSamplerRelease)(self.sampler); }
        for p in [self.pipeline_layout,self.sampled_pipeline_layout] { if !p.is_null() { (a.wgpuPipelineLayoutRelease)(p); } }
        for l in [self.layout,self.sampled_layout] { if !l.is_null() { (a.wgpuBindGroupLayoutRelease)(l); } }
    } }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_shader_equations_validate() {
        for source in [FULLSCREEN.to_owned(),format!("{MODEL}\n{VOLUME}"),format!("{MODEL}\n{PARTICLE_VERTEX}"),format!("{MODEL}\n{PARTICLE_FRAGMENT}"),format!("{MODEL}\n{COMPOSITE}")] {
            let module=naga::front::wgsl::parse_str(&source).expect("Cardinal galaxy WGSL");
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(),naga::valid::Capabilities::empty()).validate(&module).expect("Cardinal galaxy shader contracts");
        }
        assert_eq!(std::mem::size_of::<Particle>(),56);
        assert_eq!(std::mem::size_of::<[f32;472]>(),UNIFORM_BYTES as usize);
        assert_eq!(target_size([3840.,2160.]),[1600,900]);
        assert_eq!(target_size([1.,1.]),[2,2]);
    }
}
