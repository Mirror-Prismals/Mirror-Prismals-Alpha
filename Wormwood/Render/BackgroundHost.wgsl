// Host interface: resolution in pixels, elapsed seconds, and a stereo level.
// Custom files implement background(uv, time, resolution) -> vec4f.
struct BackgroundFrame { size_time:vec4f, levels:vec4f, parameters:vec4f, eye:vec4f, right:vec4f, up:vec4f, forward:vec4f };
@group(0) @binding(0) var<uniform> frame:BackgroundFrame;
struct BackgroundVertex { @builtin(position) position:vec4f, @location(0) uv:vec2f };
@vertex fn background_vertex(@builtin(vertex_index) index:u32)->BackgroundVertex {
 let uv=vec2f(f32((index<<1u)&2u),f32(index&2u));
 var out:BackgroundVertex;out.position=vec4f(uv*2.0-1.0,0.999,1.0);out.uv=vec2f(uv.x,1.0-uv.y);return out;
}
@fragment fn background_fragment(input:BackgroundVertex)->@location(0) vec4f {
 let color=background(input.uv,frame.size_time.z,frame.size_time.xy);
 return vec4f(clamp(color.rgb,vec3f(0.0),vec3f(1.0)),1.0);
}
struct AudioData { samples:array<vec4f,2048> };
struct FieldData { pixels:array<vec4f,40000> };
struct VideoData { pixels:array<u32,147456> };
@group(0) @binding(1) var<storage,read> audio_data:AudioData;
@group(0) @binding(2) var<storage,read> field_data:FieldData;
@group(0) @binding(3) var<storage,read> video_data:VideoData;
fn audio_at(position:f32)->vec2f{return audio_data.samples[min(2047u,u32(clamp(position,0.0,1.0)*2047.0))].xy;}
fn field_at(uv:vec2f)->vec4f{let p=vec2u(clamp(uv,vec2f(0.0),vec2f(0.99999))*200.0);return field_data.pixels[p.y*200u+p.x];}
fn video_at(uv:vec2f)->vec4f{let p=vec2u(clamp(uv,vec2f(0.0),vec2f(0.99999))*vec2f(512.0,288.0));let v=video_data.pixels[p.y*512u+p.x];return vec4f(f32(v&255u),f32((v>>8u)&255u),f32((v>>16u)&255u),255.0)/255.0;}

fn background_hue(c:vec3f,turns:f32)->vec3f{
 if(turns==0.0||turns==1.0){return c;}
 let hi=max(c.r,max(c.g,c.b));let lo=min(c.r,min(c.g,c.b));let delta=hi-lo;if(delta<0.000001){return c;}
 var h=select(select((c.r-c.g)/delta+4.0,(c.b-c.r)/delta+2.0,hi==c.g),(c.g-c.b)/delta,hi==c.r)/6.0;
 h=fract(h+turns+1.0);let rgb=clamp(abs(fract(vec3f(h)+vec3f(0.0,0.666666667,0.333333333))*6.0-3.0)-1.0,vec3f(0.0),vec3f(1.0));return mix(vec3f(lo),vec3f(hi),rgb);
}
