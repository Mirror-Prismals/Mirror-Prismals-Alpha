//! Upload the authored seven noise mips as a single periodic volume. The
//! source image is a grid of padded slices. Each gutter repeats the opposite
//! edge, exactly the topology of a repeating 3D sampler. Keep explicit mip
//! selection, layer coverage, lighting and integration in the shared shader.
use super::*;

const LEVEL_ROWS: [usize; 7] = [0, 528, 664, 700, 710, 716, 720];
const WIDTH: usize = 528;
const NOISE: &[u8] = crate::base_system::layer_four::cloud_system::NOISE;

fn level_pixels(level: usize) -> Vec<u8> {
    let side = 64usize >> level;
    let columns = side.min(8);
    let tile = side + 2;
    let mut out = Vec::with_capacity(side * side * side * 4);
    for z in 0..side {
        let left = z % columns * tile + 1;
        let top = LEVEL_ROWS[level] + z / columns * tile + 1;
        for y in top..top + side {
            let start = 8 + 4 * (y * WIDTH + left);
            out.extend_from_slice(&NOISE[start..start + 4 * side]);
        }
    }
    out
}

pub(super) fn specialize(source: &mut String) -> Result<(), String> {
    // Used by the full-size depth-tested sky and the separate transport pass.
    // Leave the atlas in the base scene shader and on other backends.
    let start = source
        .find("fn cloudVolumeLevel(")
        .ok_or("missing cloud level sampler")?;
    let end = source
        .find("fn cloudVolume(")
        .filter(|&i| i > start)
        .ok_or("missing cloud mip blend")?;
    source.replace_range(
        start..end,
        r#"
@group(0) @binding(2) var noiseVolume: texture_3d<f32>;
@group(0) @binding(3) var noiseSampler: sampler;
fn cloudVolumeLevel(p:vec3<f32>,level:i32)->vec4<f32> {
    return textureSampleLevel(noiseVolume,noiseSampler,fract(p),f32(level));
}
"#,
    );
    Ok(())
}

pub(super) struct Volume {
    api: &'static Api,
    texture: WGPUTexture,
    view: WGPUTextureView,
    sampler: WGPUSampler,
}

impl Volume {
    pub fn bind(&self, entries: &mut Vec<WGPUBindGroupEntry>) {
        entries.push(WGPUBindGroupEntry { binding: 2, textureView: self.view, ..Default::default() });
        entries.push(WGPUBindGroupEntry { binding: 3, sampler: self.sampler, ..Default::default() });
    }

    pub unsafe fn new(c: &Client) -> Result<Self, String> {
        let api = c.api;
        let mut volume = Self {
            api,
            texture: ptr::null_mut(),
            view: ptr::null_mut(),
            sampler: ptr::null_mut(),
        };
        volume.texture = (api.wgpuDeviceCreateTexture)(
            c.device,
            &WGPUTextureDescriptor {
                label: view("Periodic cloud density and warp field"),
                usage: WGPUTextureUsage_TextureBinding | WGPUTextureUsage_CopyDst,
                dimension: WGPUTextureDimension_3D,
                size: WGPUExtent3D {
                    width: 64,
                    height: 64,
                    depthOrArrayLayers: 64,
                },
                format: WGPUTextureFormat_RGBA8Unorm,
                mipLevelCount: LEVEL_ROWS.len() as u32,
                sampleCount: 1,
                ..Default::default()
            },
        );
        if volume.texture.is_null() {
            return Err("cloud noise volume allocation failed".into());
        }
        for level in 0..LEVEL_ROWS.len() {
            let bytes = level_pixels(level);
            let side = 64u32 >> level;
            (api.wgpuQueueWriteTexture)(
                c.queue,
                &WGPUTexelCopyTextureInfo {
                    texture: volume.texture,
                    mipLevel: level as u32,
                    aspect: WGPUTextureAspect_All,
                    ..Default::default()
                },
                bytes.as_ptr().cast(),
                bytes.len(),
                &WGPUTexelCopyBufferLayout {
                    bytesPerRow: side * 4,
                    rowsPerImage: side,
                    ..Default::default()
                },
                &WGPUExtent3D {
                    width: side,
                    height: side,
                    depthOrArrayLayers: side,
                },
            );
        }
        volume.view = (api.wgpuTextureCreateView)(volume.texture, ptr::null());
        if volume.view.is_null() {
            return Err("cloud noise volume view failed".into());
        }
        volume.sampler = (api.wgpuDeviceCreateSampler)(
            c.device,
            &WGPUSamplerDescriptor {
                addressModeU: WGPUAddressMode_Repeat,
                addressModeV: WGPUAddressMode_Repeat,
                addressModeW: WGPUAddressMode_Repeat,
                magFilter: WGPUFilterMode_Linear,
                minFilter: WGPUFilterMode_Linear,
                mipmapFilter: WGPUMipmapFilterMode_Nearest,
                lodMaxClamp: (LEVEL_ROWS.len() - 1) as f32,
                maxAnisotropy: 1,
                ..Default::default()
            },
        );
        if volume.sampler.is_null() {
            return Err("cloud noise volume sampler failed".into());
        }
        Ok(volume)
    }
}

impl Drop for Volume {
    fn drop(&mut self) {
        unsafe {
            if !self.sampler.is_null() {
                (self.api.wgpuSamplerRelease)(self.sampler);
            }
            if !self.view.is_null() {
                (self.api.wgpuTextureViewRelease)(self.view);
            }
            if !self.texture.is_null() {
                (self.api.wgpuTextureRelease)(self.texture);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_resolution_clouds_only_replace_the_level_fetch() {
        let original = include_str!("../Procedures/Shaders/triangle.wgsl");
        for layout in [SceneVertexLayout::TriangleRows, SceneVertexLayout::Interleaved] {
            let scene = layout.source(original).unwrap();
            let mut shader = format!("{scene}\n{}\n{}",world_backdrop::SKY_FRAGMENT,
                world_backdrop::opaque_entry(&scene).unwrap());
            let equations = shader[shader.find("fn cloudVolume(").unwrap()..].to_owned();
            specialize(&mut shader).unwrap();
            assert!(shader.ends_with(&equations));
            let module = naga::front::wgsl::parse_str(&shader).unwrap();
            let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all()).validate(&module).unwrap();
            let sky = module.entry_points.iter().position(|e| e.name=="fs_deferred_sky").unwrap();
            let used:Vec<_> = module.global_variables.iter()
                .filter(|(h,_)| !info.get_entry_point(sky)[*h].is_empty())
                .filter_map(|(_,v)| v.binding.as_ref().map(|b| (b.group,b.binding))).collect();
            assert_eq!(used, [(0,1), (0,2), (0,3)]);
        }
    }

    #[test]
    fn volume_matches_every_atlas_texel_including_wrap_borders() {
        assert_eq!(&NOISE[..4], &528u32.to_le_bytes());
        assert_eq!(&NOISE[4..8], &723u32.to_le_bytes());
        let mut row = 0;
        for level in 0..7 {
            let n = 64usize >> level;
            let cols = n.min(8);
            let pixels = level_pixels(level);
            assert_eq!(pixels.len(), 4 * n.pow(3));
            for z in 0..n {
                for y in 0..n + 2 {
                    for x in 0..n + 2 {
                        let u = (z % cols) * (n + 2) + x;
                        let v = row + (z / cols) * (n + 2) + y;
                        let i = 8 + (v * WIDTH + u) * 4;
                        let j = ((z * n + (y + n - 1) % n) * n + (x + n - 1) % n) * 4;
                        assert_eq!(NOISE[i..i + 4], pixels[j..j + 4]);
                    }
                }
            }
            row += (n / cols) * (n + 2);
        }
        assert_eq!(row, 723);
    }
}
