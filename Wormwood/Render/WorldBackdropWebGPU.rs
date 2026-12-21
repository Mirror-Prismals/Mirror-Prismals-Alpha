//! Native player-scene pipeline in the workstation surface. World passes keep
//! normal clip depth and materials; the optical UI is drawn after water.
use super::*;
pub(super) const SKY_FRAGMENT:&str=r#"
@fragment fn fs_deferred_sky(i:VertexOutput)->@location(0) vec4<f32> {
    return cloudComposite(i.data.xyz,expanseSky(i.data.xyz,i.material));
}
"#;
pub(super) fn opaque_entry(source:&str)->Result<String,String> {
    let start=source.find("@fragment fn fs_main").ok_or("world fragment entry missing")?;
    let mut entry=source[start..].replacen("fn fs_main","fn fs_opaque_world",1);
    // These are exactly the material classes excluded by opaque_vertices.
    // Keep all opaque shading expressions and derivatives unchanged.
    for marker in ["if i.material==121.","if i.material<=-3.5","if i.material < -1.5"] {
        let begin=entry.find(marker).ok_or("world transparency branch missing")?;
        let open=begin+entry[begin..].find('{').ok_or("world branch has no body")?;
        let mut depth=1;let mut end=None;
        for (i,b) in entry.as_bytes().iter().enumerate().skip(open+1){
            if *b==b'{'{depth+=1;}else if *b==b'}'{depth-=1;if depth==0{end=Some(i+1);break;}}
        }
        entry.replace_range(begin..end.ok_or("unclosed world transparency branch")?,"");
    }
    if entry.contains("discard"){return Err("opaque world entry still discards fragments".into());}
    Ok(entry)
}
pub(super) fn sky_prefix(vertices:&[f32])->bool {
    let corners=[[-1.,-1.],[1.,-1.],[1.,1.],[-1.,-1.],[1.,1.],[-1.,1.]];
    vertices.len()>=48&&vertices[..48].chunks_exact(8).zip(corners).all(|(v,p)|
        v[0]==p[0]&&v[1]==p[1]&&v[2].to_bits()==1f32.to_bits()-1&&v[3]==1.
        &&(-11. ..=-10.).contains(&v[7]))
}
pub(super) struct World {
    api: &'static Api,
    pub pipeline: WGPURenderPipeline,
    sky_pipeline: WGPURenderPipeline,
    sky_group: WGPUBindGroup,
    opaque_pipeline:WGPURenderPipeline,
    opaque_group:WGPUBindGroup,
    pub image:Option<super::world_image::Image>,
    audio_pipeline:WGPURenderPipeline,
    overlay:WGPUBuffer,overlay_group:WGPUBindGroup,pub overlay_count:u32,
    shader: WGPUShaderModule,
    pub texture: WGPUBuffer,
    pub group: WGPUBindGroup,
}
impl Client {
    pub unsafe fn set_audio_overlay(&mut self,triangles:&[[f32;24]])->Result<(),String>{
        if triangles.len()>24576 || triangles.iter().flatten().any(|v|!v.is_finite()){return Err("invalid audio overlay".into());}
        // An already-empty overlay has no data or visibility to update. Do not
        // serialize CPU scene preparation behind a redundant GPU drain; draw
        // still enforces the ordinary bounded frame-completion policy.
        if triangles.is_empty()&&self.world.as_ref().is_none_or(|w|w.overlay_count==0)
            &&std::env::var("WORMWOOD_WORLD_OVERLAY_NOOP").as_deref()!=Ok("0"){return Ok(());}
        self.wait()?;
        if let Some(world)=&mut self.world{world.overlay_count=(triangles.len()*3) as u32;if !triangles.is_empty(){let vertices=audio_vertices(triangles);(self.api.wgpuQueueWriteBuffer)(self.queue,world.overlay,0,vertices.as_ptr().cast(),std::mem::size_of_val(vertices.as_slice()));}}
        Ok(())
    }
    pub(crate) fn require_world_backdrop(&self)->Result<(),String>{if self.world_active&&self.world.is_some(){Ok(())}else{Err("retained game world is not prepared".into())}}
    pub(super) fn scene_texture(&self) -> WGPUBuffer {
        if self.world_active {
            self.world.as_ref().unwrap().texture
        } else {
            self.texture_buffer
        }
    }
    pub(super) fn scene_capacity(&self) -> usize {
        if self.world_active {
            crate::scene_assets::SCENE_BYTES
        } else {
            self.texture_capacity
        }
    }
    pub(super) fn scene_pipeline(&self) -> WGPURenderPipeline {
        if self.world_active {
            self.world.as_ref().unwrap().pipeline
        } else {
            self.pipeline
        }
    }
    pub unsafe fn set_world_backdrop(
        &mut self,
        root: &Path,
        enabled: bool,
    ) -> Result<bool, String> {
        let changed = self.world_active != enabled;
        if enabled && self.world.is_none() {
            self.world = Some(World::new(self, root)?);
        }
        if enabled{if let Some(image)=self.world.as_mut().and_then(|w|w.image.as_mut()){image.invalidate();}}
        if self.world_active != enabled {
            self.wait()?;
            // Bindings reference the scene's own asset buffer, never optical rows.
            self.vegetation.take();
            self.reflection_vegetation.take();
            if !self.reflection_group.is_null() {
                (self.api.wgpuBindGroupRelease)(self.reflection_group);
                self.reflection_group = ptr::null_mut();
            }
            if !self.reflection_buffer.is_null() {
                (self.api.wgpuBufferRelease)(self.reflection_buffer);
                self.reflection_buffer = ptr::null_mut();
            }
            self.water.take();
            self.water_frames.clear();
            self.release_scene_targets();
            self.reflection_count = 0;
            self.world_active = enabled;
        }
        Ok(changed)
    }
}
impl World {
    pub unsafe fn draw_sky(&self,pass:WGPURenderPassEncoder) {
        (self.api.wgpuRenderPassEncoderSetPipeline)(pass,self.sky_pipeline);
        (self.api.wgpuRenderPassEncoderSetBindGroup)(pass,0,self.sky_group,0,ptr::null());
        (self.api.wgpuRenderPassEncoderDraw)(pass,6,1,0,0);
    }
    pub unsafe fn draw_after_sky(&self,pass:WGPURenderPassEncoder,count:u32,opaque_end:u32) {
        if opaque_end>6 {
            (self.api.wgpuRenderPassEncoderSetPipeline)(pass,self.opaque_pipeline);
            (self.api.wgpuRenderPassEncoderSetBindGroup)(pass,0,self.opaque_group,0,ptr::null());
            (self.api.wgpuRenderPassEncoderDraw)(pass,opaque_end-6,1,6,0);
        }
        if count>opaque_end{
            (self.api.wgpuRenderPassEncoderSetPipeline)(pass,self.pipeline);
            (self.api.wgpuRenderPassEncoderSetBindGroup)(pass,0,self.group,0,ptr::null());
            (self.api.wgpuRenderPassEncoderDraw)(pass,count-opaque_end,1,opaque_end,0);
        }
    }
    pub unsafe fn draw(&self,pass:WGPURenderPassEncoder,count:u32,opaque_end:u32,sky_first:bool)->bool {
        let deferred=sky_first&&opaque_end>=6&&sky_last_enabled();
        (self.api.wgpuRenderPassEncoderSetPipeline)(pass,self.pipeline);
        (self.api.wgpuRenderPassEncoderSetBindGroup)(pass,0,self.group,0,ptr::null());
        if deferred {
            // Alpha-one geometry cannot depend on the sky color behind it.
            // Draw it first so covered sky pixels fail depth before expensive
            // volumetric shading. LessEqual lets the sky keep its original
            // first-drawn priority at equal depth; transparency remains last.
            (self.api.wgpuRenderPassEncoderSetPipeline)(pass,self.opaque_pipeline);
            (self.api.wgpuRenderPassEncoderSetBindGroup)(pass,0,self.opaque_group,0,ptr::null());
            if opaque_end>6{(self.api.wgpuRenderPassEncoderDraw)(pass,opaque_end-6,1,6,0);}
            (self.api.wgpuRenderPassEncoderSetPipeline)(pass,self.sky_pipeline);
            (self.api.wgpuRenderPassEncoderSetBindGroup)(pass,0,self.sky_group,0,ptr::null());
            (self.api.wgpuRenderPassEncoderDraw)(pass,6,1,0,0);
            if count>opaque_end{
                (self.api.wgpuRenderPassEncoderSetPipeline)(pass,self.pipeline);
                (self.api.wgpuRenderPassEncoderSetBindGroup)(pass,0,self.group,0,ptr::null());
                (self.api.wgpuRenderPassEncoderDraw)(pass,count-opaque_end,1,opaque_end,0);
            }
        }else{(self.api.wgpuRenderPassEncoderDraw)(pass,count,1,0,0);}
        deferred
    }
    pub unsafe fn draw_audio(&self,pass:WGPURenderPassEncoder){if self.overlay_count>0{(self.api.wgpuRenderPassEncoderSetPipeline)(pass,self.audio_pipeline);(self.api.wgpuRenderPassEncoderSetBindGroup)(pass,0,self.overlay_group,0,ptr::null());(self.api.wgpuRenderPassEncoderDraw)(pass,self.overlay_count,1,0,0);}}
    unsafe fn new(c: &Client, _root: &Path) -> Result<Self, String> {
        let api = c.api;
        let mut out = Self {
            api,
            pipeline: ptr::null_mut(),
            sky_pipeline:ptr::null_mut(),sky_group:ptr::null_mut(),
            opaque_pipeline:ptr::null_mut(),opaque_group:ptr::null_mut(),
            audio_pipeline:ptr::null_mut(),image:None,overlay:ptr::null_mut(),overlay_group:ptr::null_mut(),overlay_count:0,
            shader: ptr::null_mut(),
            texture: ptr::null_mut(),
            group: ptr::null_mut(),
        };
        // A separate sky entry has no discard path, allowing early depth
        // rejection before volumetric cloud marching on covered pixels.
        let original=include_str!("../Procedures/Shaders/triangle.wgsl");
        let source=format!("{original}\n{SKY_FRAGMENT}\n{}",opaque_entry(original)?);
        let wgsl = WGPUShaderSourceWGSL {
            chain: WGPUChainedStruct {
                next: ptr::null(),
                sType: WGPUSType_ShaderSourceWGSL,
            },
            code: view(&source),
        };
        out.shader = (api.wgpuDeviceCreateShaderModule)(
            c.device,
            &WGPUShaderModuleDescriptor {
                nextInChain: &wgsl.chain,
                label: view("Live world camera"),
            },
        );
        let blend = WGPUBlendState {
            color: WGPUBlendComponent {
                operation: WGPUBlendOperation_Add,
                srcFactor: WGPUBlendFactor_SrcAlpha,
                dstFactor: WGPUBlendFactor_OneMinusSrcAlpha,
            },
            alpha: WGPUBlendComponent {
                operation: WGPUBlendOperation_Add,
                srcFactor: WGPUBlendFactor_One,
                dstFactor: WGPUBlendFactor_OneMinusSrcAlpha,
            },
        };
        let target = WGPUColorTargetState {
            blend: &blend,
            format: c.format,
            writeMask: WGPUColorWriteMask_All,
            ..Default::default()
        };
        let fragment = WGPUFragmentState {
            module: out.shader,
            entryPoint: view("fs_main"),
            targetCount: 1,
            targets: &target,
            ..Default::default()
        };
        let mut depth = WGPUDepthStencilState {
            format: WGPUTextureFormat_Depth32Float,
            depthWriteEnabled: WGPUOptionalBool_True,
            depthCompare: WGPUCompareFunction_Less,
            ..Default::default()
        };
        let mut descriptor=WGPURenderPipelineDescriptor {
                vertex: WGPUVertexState {
                    module: out.shader,
                    entryPoint: view("vs_main"),
                    ..Default::default()
                },
                primitive: WGPUPrimitiveState {
                    topology: WGPUPrimitiveTopology_TriangleList,
                    frontFace: WGPUFrontFace_CCW,
                    cullMode: WGPUCullMode_None,
                    ..Default::default()
                },
                multisample: WGPUMultisampleState {
                    count: 1,
                    mask: u32::MAX,
                    ..Default::default()
                },
                fragment: &fragment,
                depthStencil: &depth,
                ..Default::default()
            };
        out.pipeline=(api.wgpuDeviceCreateRenderPipeline)(c.device,&descriptor);
        depth.depthWriteEnabled=WGPUOptionalBool_False;
        out.audio_pipeline=(api.wgpuDeviceCreateRenderPipeline)(c.device,&descriptor);
        depth.depthWriteEnabled=WGPUOptionalBool_True;
        depth.depthCompare=WGPUCompareFunction_LessEqual;
        let sky_fragment=WGPUFragmentState{module:out.shader,entryPoint:view("fs_deferred_sky"),
            targetCount:1,targets:&target,..Default::default()};
        descriptor.fragment=&sky_fragment;
        out.sky_pipeline=(api.wgpuDeviceCreateRenderPipeline)(c.device,&descriptor);
        depth.depthCompare=WGPUCompareFunction_Less;
        let opaque_target=WGPUColorTargetState{format:c.format,writeMask:WGPUColorWriteMask_All,..Default::default()};
        let opaque_fragment=WGPUFragmentState{module:out.shader,entryPoint:view("fs_opaque_world"),targetCount:1,targets:&opaque_target,..Default::default()};
        descriptor.fragment=&opaque_fragment;
        out.opaque_pipeline=(api.wgpuDeviceCreateRenderPipeline)(c.device,&descriptor);
        let bytes =
            crate::scene_assets::scene_bytes(&[1, 0, 0, 0, 1, 0, 0, 0, 255, 255, 255, 255])?;
        out.texture = (api.wgpuDeviceCreateBuffer)(
            c.device,
            &WGPUBufferDescriptor {
                size: bytes.len() as u64,
                usage: WGPUBufferUsage_Storage | WGPUBufferUsage_CopyDst,
                ..Default::default()
            },
        );
        if out.audio_pipeline.is_null() || out.shader.is_null() || out.pipeline.is_null() || out.sky_pipeline.is_null() || out.opaque_pipeline.is_null() || out.texture.is_null() {
            return Err("live world camera resources failed".into());
        }
        (api.wgpuQueueWriteBuffer)(c.queue, out.texture, 0, bytes.as_ptr().cast(), bytes.len());
        let layout = (api.wgpuRenderPipelineGetBindGroupLayout)(out.pipeline, 0);
        let entries = [
            WGPUBindGroupEntry {
                binding: 0,
                buffer: c.vertex_buffer,
                size: crate::scene_limits::SCENE_BUFFER_BYTES,
                ..Default::default()
            },
            WGPUBindGroupEntry {
                binding: 1,
                buffer: out.texture,
                size: bytes.len() as u64,
                ..Default::default()
            },
        ];
        out.group = (api.wgpuDeviceCreateBindGroup)(
            c.device,
            &WGPUBindGroupDescriptor {
                layout,
                entryCount: 2,
                entries: entries.as_ptr(),
                ..Default::default()
            },
        );
        out.overlay=(api.wgpuDeviceCreateBuffer)(c.device,&WGPUBufferDescriptor{size:crate::scene_limits::SCENE_BUFFER_BYTES,usage:WGPUBufferUsage_Storage|WGPUBufferUsage_CopyDst,..Default::default()});
        let audio_layout=(api.wgpuRenderPipelineGetBindGroupLayout)(out.audio_pipeline,0);
        let mut overlay_entries=entries;overlay_entries[0].buffer=out.overlay;
        out.overlay_group=(api.wgpuDeviceCreateBindGroup)(c.device,&WGPUBindGroupDescriptor{layout:audio_layout,entryCount:2,entries:overlay_entries.as_ptr(),..Default::default()});
        (api.wgpuBindGroupLayoutRelease)(layout);
        (api.wgpuBindGroupLayoutRelease)(audio_layout);
        let sky_layout=(api.wgpuRenderPipelineGetBindGroupLayout)(out.sky_pipeline,0);
        out.sky_group=(api.wgpuDeviceCreateBindGroup)(c.device,&WGPUBindGroupDescriptor{layout:sky_layout,
            entryCount:2,entries:entries.as_ptr(),..Default::default()});
        (api.wgpuBindGroupLayoutRelease)(sky_layout);
        let opaque_layout=(api.wgpuRenderPipelineGetBindGroupLayout)(out.opaque_pipeline,0);
        out.opaque_group=(api.wgpuDeviceCreateBindGroup)(c.device,&WGPUBindGroupDescriptor{layout:opaque_layout,
            entryCount:2,entries:entries.as_ptr(),..Default::default()});
        (api.wgpuBindGroupLayoutRelease)(opaque_layout);
        if out.overlay_group.is_null() || out.group.is_null() || out.sky_group.is_null() || out.opaque_group.is_null() {
            return Err("live world camera bindings failed".into());
        }
        check_errors()?;
        Ok(out)
    }
}
impl Drop for World {
    fn drop(&mut self) {
        unsafe {
            if !self.opaque_group.is_null(){(self.api.wgpuBindGroupRelease)(self.opaque_group);}
            if !self.opaque_pipeline.is_null(){(self.api.wgpuRenderPipelineRelease)(self.opaque_pipeline);}
            if !self.sky_group.is_null(){(self.api.wgpuBindGroupRelease)(self.sky_group);}
            if !self.sky_pipeline.is_null(){(self.api.wgpuRenderPipelineRelease)(self.sky_pipeline);}
            if !self.audio_pipeline.is_null(){(self.api.wgpuRenderPipelineRelease)(self.audio_pipeline);}
            if !self.overlay_group.is_null(){(self.api.wgpuBindGroupRelease)(self.overlay_group);}
            if !self.overlay.is_null(){(self.api.wgpuBufferRelease)(self.overlay);}
            if !self.group.is_null() {
                (self.api.wgpuBindGroupRelease)(self.group);
            }
            if !self.pipeline.is_null() {
                (self.api.wgpuRenderPipelineRelease)(self.pipeline);
            }
            if !self.shader.is_null() {
                (self.api.wgpuShaderModuleRelease)(self.shader);
            }
            if !self.texture.is_null() {
                (self.api.wgpuBufferRelease)(self.texture);
            }
        }
    }
}

fn sky_last_enabled()->bool {
    static ENABLED:std::sync::OnceLock<bool>=std::sync::OnceLock::new();
    *ENABLED.get_or_init(||std::env::var("WORMWOOD_WORLD_SKY_LAST").as_deref()!=Ok("0"))
}

// The shared scene shader reads interleaved position/data vec4 pairs. Host
// triangle packets store three positions followed by three data values.
fn audio_vertices(triangles:&[[f32;24]])->Vec<f32>{
 let mut vertices=Vec::with_capacity(triangles.len()*24);
 for t in triangles{for i in 0..3{vertices.extend_from_slice(&t[i*4..i*4+4]);vertices.extend_from_slice(&t[12+i*4..16+i*4]);}}
 vertices
}
#[cfg(test)] mod audio_overlay_tests{
 #[test]fn ray_upload_matches_shared_scene_shader_vertex_abi(){
  let t=std::array::from_fn(|i|i as f32);let packed=super::audio_vertices(&[t]);
  assert_eq!(&packed[..8],&[0.,1.,2.,3.,12.,13.,14.,15.]);
  assert_eq!(&packed[16..],&[8.,9.,10.,11.,20.,21.,22.,23.]);
 }
}

#[cfg(test)] mod world_sky_tests {
    #[test] fn sky_prefix_rejects_terrain_and_partial_screen_triangles() {
        let corners=[[-1.,-1.],[1.,-1.],[1.,1.],[-1.,-1.],[1.,1.],[-1.,1.]];
        let mut vertices=Vec::new();
        for [x,y] in corners {vertices.extend_from_slice(&[x,y,f32::from_bits(1f32.to_bits()-1),1.,0.,0.,1.,-10.5]);}
        assert!(super::sky_prefix(&vertices));
        let mut terrain=vertices.clone();terrain[7]=-4096.;assert!(!super::sky_prefix(&terrain));
        vertices[0]=0.;assert!(!super::sky_prefix(&vertices));
        assert!(!super::sky_prefix(&[]));
    }
    #[test] fn deferred_sky_preserves_nearest_opaque_color_and_equal_depth_priority() {
        let sky=f32::from_bits(1f32.to_bits()-1);
        let depths=[0.,0.5,sky,f32::from_bits(sky.to_bits()-1),1.];
        for a in depths {for b in depths {for c in depths {
            let fragments=[(a,1),(b,2),(c,3)];
            let mut old=(sky,9);
            for (z,color) in fragments {if z<old.0{old=(z,color);}}
            let mut reordered=(1.,0);
            for (z,color) in fragments {if z<reordered.0{reordered=(z,color);}}
            if sky<=reordered.0{reordered=(sky,9);}
            assert_eq!(old,reordered);
        }}}
    }
    #[test] fn deferred_sky_entry_validates_and_retains_original_cloud_equations() {
        let original=include_str!("../Procedures/Shaders/triangle.wgsl");
        let source=format!("{original}\n{}",super::SKY_FRAGMENT);
        let module=naga::front::wgsl::parse_str(&source).unwrap();
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(),naga::valid::Capabilities::all()).validate(&module).unwrap();
        assert!(super::SKY_FRAGMENT.contains("cloudComposite(i.data.xyz,expanseSky(i.data.xyz,i.material))"));
        assert!(!super::SKY_FRAGMENT.contains("discard"));
    }
    #[test]
    fn flat_theatre_tags_survive_world_and_camera_dispatch() {
        // A one-ULP loss in an interpolated inner wall ID selects the outer
        // wall and turns an unencoded brightness into a work-light flag.
        let interpolated = f32::from_bits(113.0_f32.to_bits() - 1);
        assert_eq!(interpolated.floor(), 112.);
        assert!(interpolated.fract() > 0.49);

        let world = include_str!("../Procedures/Shaders/triangle.wgsl");
        let opaque = super::opaque_entry(world).unwrap();
        for source in [world, &opaque] {
            assert!(source.contains("theatreData=vec4<f32>(i.data.xyz,i.material)"));
        }
        for source in [world, &opaque, include_str!("../Procedures/Shaders/triangle.frag"),
                       include_str!("../Procedures/Shaders/triangle.gl.frag")] {
            for name in ["exteriorSurface", "carpetSurface", "tableSurface", "theatreSample"] {
                assert!(source.contains(&format!("return {name}(theatreData")));
            }
        }
        let camera = include_str!("../Procedures/Shaders/workstation.wgsl");
        assert!(camera.contains("@interpolate(flat) cameraMaterial:f32"));
        assert!(camera.contains("let tag=input.cameraMaterial;"));
        assert!(camera.contains("surface=vec4<f32>(input.cameraData.xyz,tag)"));
        for source in [camera, include_str!("WorkstationCameraColor.wgsl"),
                       include_str!("WorkstationPrerender.wgsl"), include_str!("WorkstationPrerenderDepth.wgsl")] {
            assert!(source.contains("return theatreCameraColor(input);"));
            assert!(!source.contains("input.cameraData.w"));
        }
    }
    #[test] fn opaque_world_entry_excludes_only_transparent_branches() {
        let original=include_str!("../Procedures/Shaders/triangle.wgsl");
        let opaque=super::opaque_entry(original).unwrap();
        assert!(!opaque.contains("discard"));
        assert!(!opaque.contains("colorEmotion("));
        assert!(!opaque.contains("playerSample("));
        for material in ["rockDiffuse(","exteriorSurface(","carpetSurface(","tableSurface(","theatreSample(","soilDiffuse("] {
            assert!(opaque.contains(material));
        }
        // The ordinary game compiles all three entries together, sharing the
        // unchanged full fragment for its transparent suffix.
        let source=format!("{original}\n{}\n{opaque}",super::SKY_FRAGMENT);
        let module=naga::front::wgsl::parse_str(&source).unwrap();
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(),naga::valid::Capabilities::all()).validate(&module).unwrap();
        for name in ["fs_main","fs_opaque_world","fs_deferred_sky"] {
            assert!(module.entry_points.iter().any(|entry|entry.name==name&&entry.stage==naga::ShaderStage::Fragment));
        }
        assert!(source.starts_with(original));
        assert!(super::opaque_entry("@fragment fn fs_main() {}").is_err());
    }
}
