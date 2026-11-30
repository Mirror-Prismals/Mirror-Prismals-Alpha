// Parameters: hue.
// Editable Wormwood background. Coordinates: top-left UV, elapsed seconds, pixel resolution.
// Cardinal miraCloneSampleColor: stronger signed stereo channel, int16 processing, dual VGain.
const gain:f32=1.0;
fn background_original(uv:vec2f,time:f32,resolution:vec2f)->vec4f {let s=audio_at(floor(uv.x*666.0)/665.0);let sample=select(s.y,s.x,abs(s.x)>=abs(s.y));let processed=f32(i32(clamp(sample*32767.0*gain,-32767.0,32767.0)));let n=(clamp(processed*gain,-32767.0,32767.0)+32767.0)/65534.0;return vec4f(floor(vec3f(n,abs(n-0.5)*2.0,1.0-n)*255.0)/255.0,1.0);}


fn background(uv:vec2f,time:f32,resolution:vec2f)->vec4f {
 let result=background_original(uv,time,resolution);
 return vec4f(background_hue(result.rgb,frame.parameters.x),result.a);
}
