// Parameters: hue.
// Editable Wormwood background. Coordinates: top-left UV, elapsed seconds, pixel resolution.
// Cardinal sampleToTrueColor and stationary audio bands. Edit gain to change input sensitivity.
const gain:f32=1.0;
fn hsv(h:f32)->vec3f{return clamp(abs(fract(vec3f(h)+vec3f(0.0,0.6666667,0.3333333))*6.0-3.0)-1.0,vec3f(0.0),vec3f(1.0));}
fn background_original(uv:vec2f,time:f32,resolution:vec2f)->vec4f {let s=audio_at(uv.x);let sample=clamp((s.x+s.y)*0.5*gain,-1.0,1.0);return vec4f(hsv(pow((sample+1.0)*0.5,3.0)),1.0);}


fn background(uv:vec2f,time:f32,resolution:vec2f)->vec4f {
 let result=background_original(uv,time,resolution);
 return vec4f(background_hue(result.rgb,frame.parameters.x),result.a);
}
