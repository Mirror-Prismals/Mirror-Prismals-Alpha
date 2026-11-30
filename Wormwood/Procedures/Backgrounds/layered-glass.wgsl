// Parameters: hue.
// Editable Wormwood background. Coordinates: top-left UV, elapsed seconds, pixel resolution.
// Cardinal UiLayeredGlass rectangle arrangement, composited as unlit display color.
const tint=vec3f(0.82,0.25,0.33);const opacity:f32=0.14;
fn background_original(uv:vec2f,time:f32,resolution:vec2f)->vec4f{var color=vec3f(0.12,0.025,0.045);for(var i=0;i<23;i++){var rect=vec4f(0.347+f32(i-15)*0.016,-0.008+f32(i-15)*0.029,0.50,0.82);if(i<7){rect=vec4f(0.045+f32(i)*0.014,0.235-f32(i)*0.028,0.60,0.57);}else if(i<15){rect=vec4f(0.26+f32(i-7)*0.016,0.025+f32(i-7)*0.032,0.50,0.81);}let p=(uv-rect.xy)*resolution;let size=rect.zw*resolution;if(all(p>=vec2f(0.0))&&all(p<=size)){color=mix(color,tint,opacity);if(p.x<1.0||p.y<1.0){color=mix(color,vec3f(1.0,0.77,0.79),0.16);}}}return vec4f(color,1.0);}


fn background(uv:vec2f,time:f32,resolution:vec2f)->vec4f {
 let result=background_original(uv,time,resolution);
 return vec4f(background_hue(result.rgb,frame.parameters.x),result.a);
}
