@group(0) @binding(0) var<storage,read> data:array<vec4<f32>>;
@group(0) @binding(1) var atlas:texture_2d<f32>;
@group(0) @binding(2) var texSampler:sampler;
struct V { @builtin(position) position:vec4<f32>, @location(0) uv:vec2<f32>, @location(1) color:vec4<f32> }
@vertex fn vs(@builtin(vertex_index) i:u32)->V {var v:V;let p=data[i*2];v.position=vec4<f32>(p.xy,0.0,1.0);v.uv=p.zw;v.color=data[i*2+1];return v;}
@fragment fn fs(v:V)->@location(0) vec4<f32>{let pixel=textureSample(atlas,texSampler,v.uv);return pixel*vec4<f32>(v.color.rgb*v.color.a,v.color.a);}
