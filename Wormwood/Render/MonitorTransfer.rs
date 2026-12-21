//! Only the parked workstation uses this path. Its WebGPU device is separate
//! from the game's. A queue-ordered compute pass reduces the unlit display to
//! the screen texture before crossing that boundary. Never wait on a live draw.
use super::*;
use crate::scene_assets::{SCREEN_BYTES, SCREEN_HEIGHT, SCREEN_WIDTH};
use std::sync::{Arc, atomic::{AtomicU32, Ordering}};

const SHADER: &str = r#"
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> screen: array<u32>;
@compute @workgroup_size(8, 8)
fn display(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(source);
    let dst = vec2<u32>(512, 288);
    if any(id.xy >= dst) { return; }
    // Integer round-to-nearest for the fit, floor for the sample. As in
    // SceneAssets, odd spare pixels go on the right and bottom.
    var fit = dst;
    if size.x * dst.y > size.y * dst.x {
        fit.y = max(1u, (size.y * dst.x + size.x / 2u) / size.x);
    } else {
        fit.x = max(1u, (size.x * dst.y + size.y / 2u) / size.y);
    }
    let start = (dst - fit) / 2u;
    var pixel = 0u;
    if all(id.xy >= start) && all(id.xy < start + fit) {
        let src = (id.xy - start) * size / fit;
        let rgb = textureLoad(source, vec2<i32>(src), 0).rgb;
        pixel = pack4x8unorm(vec4<f32>(rgb, 1.0));
    }
    screen[id.y * dst.x + id.x] = pixel;
}
"#;
const _: () = assert!(SCREEN_WIDTH == 512 && SCREEN_HEIGHT == 288);

#[derive(Default)]
struct Slot {
    buffer: WGPUBuffer,
    pending: Option<(u64, Arc<AtomicU32>)>,
}

// The callback owns a reference even if the window was closed, resized or
// refocused. It never touches a renderer, buffer, or the owning thread.
unsafe extern "C" fn ready(status: WGPUMapAsyncStatus, _: WGPUStringView, data: *mut c_void, _: *mut c_void) {
    let state = Arc::from_raw(data.cast::<AtomicU32>());
    state.store(if status == WGPUMapAsyncStatus_Success { 1 } else { 2 }, Ordering::Release);
}

pub(super) struct Transfer {
    api: &'static Api,
    pipeline: WGPUComputePipeline,
    group: WGPUBindGroup,
    packed: WGPUBuffer,
    slots: [Slot; 2],
    submitted: u64,
    published: u64,
}
impl Transfer {
    pub(super) unsafe fn new(api: &'static Api, device: WGPUDevice, source: WGPUTextureView) -> Result<Self, String> {
        let mut t = Self {api, pipeline:ptr::null_mut(), group:ptr::null_mut(), packed:ptr::null_mut(),
            slots: Default::default(), submitted:0, published:0};
        let shader = WGPUShaderSourceWGSL {
            chain: WGPUChainedStruct {next:ptr::null(), sType:WGPUSType_ShaderSourceWGSL}, code:view(SHADER)
        };
        let module = (api.wgpuDeviceCreateShaderModule)(device, &WGPUShaderModuleDescriptor {
            nextInChain:&shader.chain, label:view("Monitor downsample")
        });
        if module.is_null() { return Err("monitor shader failed".into()); }
        t.pipeline = (api.wgpuDeviceCreateComputePipeline)(device, &WGPUComputePipelineDescriptor {
            label:view("Monitor downsample"), compute:WGPUProgrammableStageDescriptor {
                module, entryPoint:view("display"), ..Default::default()
            }, ..Default::default()
        });
        (api.wgpuShaderModuleRelease)(module);
        if t.pipeline.is_null() { return Err("monitor pipeline failed".into()); }
        check_errors()?;
        let buffer = |usage| (api.wgpuDeviceCreateBuffer)(device, &WGPUBufferDescriptor {
            label:view("Parked monitor pixels"), size:SCREEN_BYTES as u64, usage, ..Default::default()
        });
        t.packed = buffer(WGPUBufferUsage_Storage | WGPUBufferUsage_CopySrc);
        if t.packed.is_null() {return Err("monitor storage allocation failed".into());}
        for slot in &mut t.slots {
            slot.buffer = buffer(WGPUBufferUsage_CopyDst | WGPUBufferUsage_MapRead);
            if slot.buffer.is_null() {return Err("monitor staging allocation failed".into());}
        }
        let layout = (api.wgpuComputePipelineGetBindGroupLayout)(t.pipeline, 0);
        if layout.is_null() {return Err("monitor layout failed".into());}
        let entries = [
            WGPUBindGroupEntry {binding:0,textureView:source,..Default::default()},
            WGPUBindGroupEntry {binding:1,buffer:t.packed,size:SCREEN_BYTES as u64,..Default::default()},
        ];
        t.group = (api.wgpuDeviceCreateBindGroup)(device,&WGPUBindGroupDescriptor {
            label:view("Resident screen"), layout, entries:entries.as_ptr(), entryCount:entries.len(), ..Default::default()
        });
        (api.wgpuBindGroupLayoutRelease)(layout);
        if t.group.is_null() {return Err("monitor binding failed".into());}
        check_errors()?;
        Ok(t)
    }

    pub(super) fn full(&self) -> bool { self.slots.iter().all(|s| s.pending.is_some()) }

    pub(super) unsafe fn encode(&self, encoder: WGPUCommandEncoder) -> Result<usize,String> {
        let i = self.slots.iter().position(|s| s.pending.is_none()).ok_or("no free monitor buffer")?;
        let a = self.api;
        let pass = (a.wgpuCommandEncoderBeginComputePass)(encoder, &WGPUComputePassDescriptor {
            label:view("Fit parked display"), ..Default::default()
        });
        if pass.is_null() {return Err("monitor pass failed".into());}
        (a.wgpuComputePassEncoderSetPipeline)(pass,self.pipeline);
        (a.wgpuComputePassEncoderSetBindGroup)(pass,0,self.group,0,ptr::null());
        (a.wgpuComputePassEncoderDispatchWorkgroups)(pass,64,36,1);
        (a.wgpuComputePassEncoderEnd)(pass);
        (a.wgpuComputePassEncoderRelease)(pass);
        (a.wgpuCommandEncoderCopyBufferToBuffer)(encoder,self.packed,0,self.slots[i].buffer,0,SCREEN_BYTES as u64);
        Ok(i)
    }

    pub(super) unsafe fn map(&mut self, i: usize) {
        let state = Arc::new(AtomicU32::new(0));
        self.submitted += 1;
        self.slots[i].pending = Some((self.submitted,state.clone()));
        (self.api.wgpuBufferMapAsync)(self.slots[i].buffer,WGPUMapMode_Read,0,SCREEN_BYTES,
            WGPUBufferMapCallbackInfo {mode:WGPUCallbackMode_AllowProcessEvents,callback:Some(ready),
                userdata1:Arc::into_raw(state).cast_mut().cast(),..Default::default()});
    }

    pub(super) unsafe fn poll(&mut self, instance: WGPUInstance, device: WGPUDevice) -> Result<Option<Vec<u8>>,String> {
        if self.slots.iter().all(|s| s.pending.is_none()) {return Ok(None);}
        let a = self.api;
        (a.wgpuDevicePoll)(device,0,ptr::null());
        (a.wgpuInstanceProcessEvents)(instance);
        check_errors()?;
        let mut result = None;
        for slot in &mut self.slots {
            let Some((seq, state)) = &slot.pending else {continue};
            match state.load(Ordering::Acquire) {
                0 => continue,
                1 => (),
                _ => return Err("parked monitor buffer mapping failed".into()),
            }
            if *seq > self.published {
                let bytes = (a.wgpuBufferGetConstMappedRange)(slot.buffer,0,SCREEN_BYTES);
                if bytes.is_null() {return Err("parked monitor returned no data".into());}
                result = Some(std::slice::from_raw_parts(bytes.cast::<u8>(),SCREEN_BYTES).to_vec());
                self.published = *seq;
            }
            (a.wgpuBufferUnmap)(slot.buffer);
            slot.pending = None;
        }
        Ok(result)
    }
}
impl Drop for Transfer {
    fn drop(&mut self) { unsafe {
        let a = self.api;
        for slot in &self.slots {
            if slot.pending.is_some() {(a.wgpuBufferUnmap)(slot.buffer);}
            if !slot.buffer.is_null() {(a.wgpuBufferRelease)(slot.buffer);}
        }
        if !self.group.is_null() {(a.wgpuBindGroupRelease)(self.group);}
        if !self.pipeline.is_null() {(a.wgpuComputePipelineRelease)(self.pipeline);}
        if !self.packed.is_null() {(a.wgpuBufferRelease)(self.packed);}
    }}
}

#[cfg(test)]
mod tests {
    #[test]
    fn monitor_shader_validates() {
        let module = naga::front::wgsl::parse_str(super::SHADER).unwrap();
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(),naga::valid::Capabilities::empty())
            .validate(&module).unwrap();
    }
}
