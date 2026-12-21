//! March only volumetric cloud transport at the selected resolution. The
//! celestial background is evaluated at framebuffer resolution before applying
//! the interpolated cloud light/transmission, keeping stars sharp at every preset.
use super::*;
#[path = "CloudVolume.rs"]
mod cloud_volume;

pub(super) fn divisor() -> u32 {
    #[cfg(target_os = "macos")]
    unsafe {
        unsafe extern "C" {
            fn ww_cloud_divisor() -> u32;
        }
        return ww_cloud_divisor();
    }
    #[cfg(not(target_os = "macos"))]
    { crate::pause_menu::preferences::clouds() }
}

pub(super) const SEPARATED_SKY: &str = r#"
@group(1) @binding(0) var cloudTransportImage: texture_2d<f32>;
@vertex fn vs_deferred_cloud_sky(@builtin(vertex_index) index:u32)->VertexOutput {
    let v=sceneVertex(index);
    var o:VertexOutput;
    o.position=v.position;
    o.screen=o.position.xy/o.position.w;
    o.viewDistance=o.position.w;
    o.data=v.data;
    o.material=o.data.w;
    o.soilUV=vec2<f32>(0.0);
    // The sky-first compositor never writes depth. Its deferred equivalent
    // therefore fills only untouched clear-depth pixels, including when world
    // geometry occupies the original sky quad's depth (one ULP below far).
    o.position.z=o.position.w;
    return o;
}
@fragment fn fs_cloud_transport(i:VertexOutput)->@location(0) vec4<f32> {
    return cloudTransport(i.data.xyz);
}
fn sampleCloudTransport(uv:vec2<f32>)->vec4<f32> {
    let size=vec2<i32>(textureDimensions(cloudTransportImage));
    let p=uv*vec2<f32>(size)-0.5;
    let base=vec2<i32>(floor(p));
    let lo=clamp(base,vec2<i32>(0),size-1);
    let hi=clamp(base+1,vec2<i32>(0),size-1);
    let f=fract(p);
    return mix(mix(textureLoad(cloudTransportImage,lo,0),textureLoad(cloudTransportImage,vec2<i32>(hi.x,lo.y),0),f.x),
               mix(textureLoad(cloudTransportImage,vec2<i32>(lo.x,hi.y),0),textureLoad(cloudTransportImage,hi,0),f.x),f.y);
}
@fragment fn fs_full_resolution_sky(i:VertexOutput)->@location(0) vec4<f32> {
    let cloud=sampleCloudTransport(vec2<f32>(i.screen.x*0.5+0.5,0.5-i.screen.y*0.5));
    let background=expanseSky(i.data.xyz,i.material);
    return vec4<f32>(cloud.rgb+background.rgb*cloud.a,1.0);
}
"#;

fn can_defer_after_opaque(enabled: bool, standard_scene: bool, has_opaque_pipeline: bool, opaque_vertices: u32, vertices: &[f32]) -> bool {
    enabled && standard_scene && has_opaque_pipeline && opaque_vertices>=6
        && super::world_backdrop::sky_prefix(vertices)
}

pub(super) struct Sky {
    api: &'static Api,
    pub size: (u32, u32),
    // Scene ownership can change without a resize when entering the computer.
    pub source_buffer: WGPUBuffer,
    texture: WGPUTexture,
    view: WGPUTextureView,
    layer_pipeline: WGPURenderPipeline,
    composite_pipeline: WGPURenderPipeline,
    deferred_pipeline: WGPURenderPipeline,
    deferred_enabled: bool,
    layer_group: WGPUBindGroup,
    composite_group: WGPUBindGroup,
    texture_group: WGPUBindGroup,
    deferred_group: WGPUBindGroup,
    deferred_texture_group: WGPUBindGroup,
}
impl Sky {
    pub unsafe fn new(c: &Client, size: (u32, u32)) -> Result<Self, String> {
        let api = c.api;
        let mut s = Self {
            api, size, source_buffer: c.scene_texture(),
            texture: ptr::null_mut(), view: ptr::null_mut(),
            layer_pipeline: ptr::null_mut(), composite_pipeline: ptr::null_mut(),
            deferred_pipeline: ptr::null_mut(),
            deferred_enabled: std::env::var("WORMWOOD_CLOUD_EARLY_DEPTH").as_deref()!=Ok("0"),
            layer_group: ptr::null_mut(), composite_group: ptr::null_mut(), texture_group: ptr::null_mut(),
            deferred_group: ptr::null_mut(), deferred_texture_group: ptr::null_mut(),
        };
        // Transport is linear light plus transmittance, not display-referred RGBA.
        // Floating point avoids both sRGB conversion and 8-bit dark-sky banding.
        s.texture = (api.wgpuDeviceCreateTexture)(c.device, &WGPUTextureDescriptor {
            label: view("Low-resolution cloud transport"),
            dimension: WGPUTextureDimension_2D,
            size: WGPUExtent3D { width: size.0, height: size.1, depthOrArrayLayers: 1 },
            format: WGPUTextureFormat_RGBA16Float,
            usage: WGPUTextureUsage_RenderAttachment | WGPUTextureUsage_TextureBinding,
            mipLevelCount: 1, sampleCount: 1, ..Default::default()
        });
        if s.texture.is_null() { return Err("cloud transport allocation failed".into()); }
        s.view = (api.wgpuTextureCreateView)(s.texture, ptr::null());
        if s.view.is_null() { return Err("cloud transport view failed".into()); }
        // These entries use the production sky functions and actual sky rays.
        // No star/celestial image is ever reduced to the cloud target resolution.
        let mut source = c.scene_vertex_source(include_str!("../Procedures/Shaders/triangle.wgsl"))?;
        let volume = if !c.workstation && std::env::var("WORMWOOD_GAME_CLOUD_VOLUME").as_deref() != Ok("0") {
            cloud_volume::specialize(&mut source)?;
            Some(cloud_volume::Volume::new(c)?)
        } else { None };
        source.push_str(SEPARATED_SKY);
        let wgsl = WGPUShaderSourceWGSL {
            chain: WGPUChainedStruct { next: ptr::null(), sType: WGPUSType_ShaderSourceWGSL },
            code: view(&source),
        };
        let shader = (api.wgpuDeviceCreateShaderModule)(c.device, &WGPUShaderModuleDescriptor {
            nextInChain: &wgsl.chain, label: view("Separated clouds and full-resolution sky"), ..Default::default()
        });
        if shader.is_null() { return Err("cloud transport shader failed".into()); }
        let layer_target = WGPUColorTargetState {
            format: WGPUTextureFormat_RGBA16Float, writeMask: WGPUColorWriteMask_All, ..Default::default()
        };
        let full_target = WGPUColorTargetState {
            format: c.format, writeMask: WGPUColorWriteMask_All, ..Default::default()
        };
        let layer_fs = WGPUFragmentState {
            module: shader, entryPoint: view("fs_cloud_transport"),
            targetCount: 1, targets: &layer_target, ..Default::default()
        };
        let full_fs = WGPUFragmentState {
            module: shader, entryPoint: view("fs_full_resolution_sky"),
            targetCount: 1, targets: &full_target, ..Default::default()
        };
        let mut depth = WGPUDepthStencilState {
            format: WGPUTextureFormat_Depth32Float,
            depthWriteEnabled: WGPUOptionalBool_False,
            depthCompare: WGPUCompareFunction_Always, ..Default::default()
        };
        let mut descriptor = WGPURenderPipelineDescriptor {
            label: view("March reduced-resolution clouds"),
            vertex: WGPUVertexState { module: shader, entryPoint: view("vs_main"), ..Default::default() },
            primitive: WGPUPrimitiveState { topology: WGPUPrimitiveTopology_TriangleList, ..Default::default() },
            multisample: WGPUMultisampleState { count: 1, mask: u32::MAX, ..Default::default() },
            fragment: &layer_fs, ..Default::default()
        };
        s.layer_pipeline = (api.wgpuDeviceCreateRenderPipeline)(c.device, &descriptor);
        descriptor.label = view("Full-resolution celestial sky with reduced clouds");
        descriptor.fragment = &full_fs;
        descriptor.depthStencil = &depth;
        s.composite_pipeline = (api.wgpuDeviceCreateRenderPipeline)(c.device, &descriptor);
        depth.depthCompare = WGPUCompareFunction_LessEqual;
        descriptor.label = view("Depth-rejected full-resolution celestial sky");
        descriptor.vertex.entryPoint = view("vs_deferred_cloud_sky");
        s.deferred_pipeline = (api.wgpuDeviceCreateRenderPipeline)(c.device, &descriptor);
        (api.wgpuShaderModuleRelease)(shader);
        if s.layer_pipeline.is_null() || s.composite_pipeline.is_null() || s.deferred_pipeline.is_null() {
            return Err("separated sky pipeline failed".into());
        }
        let mut entries = vec![
            WGPUBindGroupEntry { binding: 0, buffer: c.vertex_buffer, size: crate::scene_limits::SCENE_BUFFER_BYTES, ..Default::default() },
            WGPUBindGroupEntry { binding: 1, buffer: s.source_buffer, size: c.scene_capacity() as u64, ..Default::default() },
        ];
        // Bind groups retain their resources after this constructor returns.
        // Only the transport pass marches clouds. The two sky passes consume
        // its result and must keep their two-entry scene layouts.
        if let Some(noise) = &volume {
            entries.push(WGPUBindGroupEntry { binding: 2, textureView: noise.view, ..Default::default() });
            entries.push(WGPUBindGroupEntry { binding: 3, sampler: noise.sampler, ..Default::default() });
        }
        // Automatically inferred layouts are pipeline-exclusive. Each sky
        // pipeline owns compatible groups even though their resources match.
        for (pipeline, group) in [(s.layer_pipeline, &mut s.layer_group), (s.composite_pipeline, &mut s.composite_group), (s.deferred_pipeline, &mut s.deferred_group)] {
            let layout = (api.wgpuRenderPipelineGetBindGroupLayout)(pipeline, 0);
            if layout.is_null() { return Err("separated sky scene layout failed".into()); }
            *group = (api.wgpuDeviceCreateBindGroup)(c.device, &WGPUBindGroupDescriptor {
                layout, entryCount: if pipeline == s.layer_pipeline { entries.len() } else { 2 },
                entries: entries.as_ptr(), ..Default::default()
            });
            (api.wgpuBindGroupLayoutRelease)(layout);
            if group.is_null() { return Err("separated sky scene binding failed".into()); }
        }
        for (pipeline, group) in [(s.composite_pipeline, &mut s.texture_group), (s.deferred_pipeline, &mut s.deferred_texture_group)] {
            let layout = (api.wgpuRenderPipelineGetBindGroupLayout)(pipeline, 1);
            if layout.is_null() { return Err("cloud transport layout failed".into()); }
            let entry = WGPUBindGroupEntry { binding: 0, textureView: s.view, ..Default::default() };
            *group = (api.wgpuDeviceCreateBindGroup)(c.device, &WGPUBindGroupDescriptor {
                layout, entryCount: 1, entries: &entry, ..Default::default()
            });
            (api.wgpuBindGroupLayoutRelease)(layout);
            if group.is_null() { return Err("cloud transport binding failed".into()); }
        }
        check_errors()?;
        Ok(s)
    }
    pub unsafe fn encode(&self, _c: &Client, encoder: WGPUCommandEncoder) -> Result<(), String> {
        let color = WGPURenderPassColorAttachment {
            view: self.view, depthSlice: u32::MAX,
            loadOp: WGPULoadOp_Clear, storeOp: WGPUStoreOp_Store,
            clearValue: WGPUColor { r: 0., g: 0., b: 0., a: 1. }, ..Default::default()
        };
        let pass = (self.api.wgpuCommandEncoderBeginRenderPass)(encoder, &WGPURenderPassDescriptor {
            label: view("Reduced-resolution cloud transport"),
            colorAttachmentCount: 1, colorAttachments: &color, ..Default::default()
        });
        if pass.is_null() { return Err("cloud transport pass failed".into()); }
        (self.api.wgpuRenderPassEncoderSetPipeline)(pass, self.layer_pipeline);
        (self.api.wgpuRenderPassEncoderSetBindGroup)(pass, 0, self.layer_group, 0, ptr::null());
        (self.api.wgpuRenderPassEncoderDraw)(pass, 6, 1, 0, 0);
        (self.api.wgpuRenderPassEncoderEnd)(pass);
        (self.api.wgpuRenderPassEncoderRelease)(pass);
        Ok(())
    }
    pub unsafe fn composite(&self, pass: WGPURenderPassEncoder) {
        (self.api.wgpuRenderPassEncoderSetPipeline)(pass, self.composite_pipeline);
        (self.api.wgpuRenderPassEncoderSetBindGroup)(pass, 0, self.composite_group, 0, ptr::null());
        (self.api.wgpuRenderPassEncoderSetBindGroup)(pass, 1, self.texture_group, 0, ptr::null());
        (self.api.wgpuRenderPassEncoderDraw)(pass, 6, 1, 0, 0);
    }
    pub fn defer_after_opaque(&self, standard_scene: bool, has_opaque_pipeline: bool, opaque_vertices: u32, vertices: &[f32]) -> bool {
        can_defer_after_opaque(self.deferred_enabled,standard_scene,has_opaque_pipeline,opaque_vertices,vertices)
    }
    pub unsafe fn composite_deferred(&self, pass: WGPURenderPassEncoder) {
        (self.api.wgpuRenderPassEncoderSetPipeline)(pass, self.deferred_pipeline);
        (self.api.wgpuRenderPassEncoderSetBindGroup)(pass, 0, self.deferred_group, 0, ptr::null());
        (self.api.wgpuRenderPassEncoderSetBindGroup)(pass, 1, self.deferred_texture_group, 0, ptr::null());
        (self.api.wgpuRenderPassEncoderDraw)(pass, 6, 1, 0, 0);
    }
}
impl Drop for Sky {
    fn drop(&mut self) { unsafe {
        for group in [self.layer_group, self.composite_group, self.texture_group, self.deferred_group, self.deferred_texture_group] {
            if !group.is_null() { (self.api.wgpuBindGroupRelease)(group); }
        }
        for pipeline in [self.layer_pipeline, self.composite_pipeline, self.deferred_pipeline] {
            if !pipeline.is_null() { (self.api.wgpuRenderPipelineRelease)(pipeline); }
        }
        if !self.view.is_null() { (self.api.wgpuTextureViewRelease)(self.view); }
        if !self.texture.is_null() { (self.api.wgpuTextureRelease)(self.texture); }
    }}
}

#[cfg(test)]
mod tests {
    #[test]
    fn filtered_cloud_volume_shader_validates_for_both_vertex_layouts() {
        use super::SceneVertexLayout;
        for layout in [SceneVertexLayout::TriangleRows, SceneVertexLayout::Interleaved] {
            let mut source = layout.source(include_str!("../Procedures/Shaders/triangle.wgsl")).unwrap();
            super::cloud_volume::specialize(&mut source).unwrap();
            source.push_str(super::SEPARATED_SKY);
            let module = naga::front::wgsl::parse_str(&source).unwrap();
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                .validate(&module).unwrap();
        }
    }

    fn sky_vertices() -> Vec<f32> {
        [[-1.,-1.],[1.,-1.],[1.,1.],[-1.,-1.],[1.,1.],[-1.,1.]].into_iter()
            .flat_map(|[x,y]| [x,y,f32::from_bits(1f32.to_bits()-1),1.,x,y,1.,-10.5]).collect()
    }

    #[test]
    fn separated_cloud_transport_keeps_full_resolution_sky() {
        let source = format!("{}\n{}", include_str!("../Procedures/Shaders/triangle.wgsl"), super::SEPARATED_SKY);
        let module = naga::front::wgsl::parse_str(&source).unwrap();
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module).unwrap();
        assert!(super::SEPARATED_SKY.contains("return cloudTransport(i.data.xyz)"));
        assert!(super::SEPARATED_SKY.contains("let background=expanseSky(i.data.xyz,i.material)"));
    }

    #[test]
    fn cloud_sky_deferral_requires_the_verified_scene_prefix_and_opaque_pipeline() {
        let vertices=sky_vertices();
        let eligible=|enabled,standard,pipeline,count,rows:&[f32]|
            super::can_defer_after_opaque(enabled,standard,pipeline,count,rows);
        assert!(eligible(true,true,true,6,&vertices));
        assert!(eligible(true,true,true,300,&vertices));
        assert!(!eligible(false,true,true,300,&vertices));
        assert!(!eligible(true,false,true,300,&vertices));
        assert!(!eligible(true,true,false,300,&vertices));
        assert!(!eligible(true,true,true,5,&vertices));
        assert!(!eligible(true,true,true,300,&vertices[..40]));
        let mut malformed=vertices.clone();malformed[2]=0.5;
        assert!(!eligible(true,true,true,300,&malformed));
    }

    #[test]
    fn deferred_cloud_sky_preserves_equal_and_far_depth_opaque_coverage() {
        // Unlike the full-resolution sky path, separated sky never wrote
        // depth. An opaque fragment equal to or beyond its old 1-ULP depth
        // must remain visible. Placing the deferred quad at exact far depth
        // fills precisely pixels that had no opaque fragment pass Less.
        let sky_depth=f32::from_bits(1f32.to_bits()-1);
        for opaque_depth in [0.,0.25,0.5,f32::from_bits(sky_depth.to_bits()-1),sky_depth,1.] {
            let opaque_wins_before=opaque_depth<1.;
            let stored_depth=if opaque_wins_before {opaque_depth} else {1.};
            let sky_wins_after=1.<=stored_depth;
            assert_eq!(opaque_wins_before,!sky_wins_after,"depth {opaque_depth:?}");
        }
        assert!(sky_depth<1.);
        // The tempting original-sky-depth comparison overwrites equal-depth
        // geometry and is deliberately not the deferred pipeline contract.
        assert!(sky_depth<=sky_depth);
        assert!(!(1.<=sky_depth));
    }
}
