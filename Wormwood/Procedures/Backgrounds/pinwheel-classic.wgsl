// Parameters: pinwheel visibility, sky hue, hill hue.
// Editable Wormwood background. Coordinates: top-left UV, elapsed seconds, pixel resolution.
// Cardinal DawBackdropPinwheelBackground.frag.wgsl hills.
fn background(uv:vec2f,time:f32,resolution:vec2f)->vec4f {
    let t = time;
    let p = vec2<f32>(vec2f(uv.x,1.0-uv.y).x, 1.0 - vec2f(uv.x,1.0-uv.y).y);
    let skyTop = vec3f(120.0,190.0,250.0)/255.0;
    let skyBottom = vec3f(10.0,80.0,200.0)/255.0;
    var col = mix(background_hue(skyTop,frame.parameters.y), background_hue(skyBottom,frame.parameters.y), clamp(p.y / 0.5, 0.0, 1.0));
    let wave0 = 0.48 + sin(p.x * 4.5 + t * 0.24) * 0.095 + cos(p.x * 11.8 + t * 0.48) * 0.020;
    let wave1 = 0.53 + sin(p.x * 5.4 + t * 0.31 + 0.7) * 0.105 + cos(p.x * 14.1 + t * 0.62) * 0.024;
    let wave2 = 0.58 + sin(p.x * 6.3 + t * 0.38 + 1.4) * 0.115 + cos(p.x * 16.3 + t * 0.76) * 0.028;
    if (p.y > wave0) { col = background_hue(vec3f(0.08,0.90,0.37),frame.parameters.z); }
    if (p.y > wave1) { col = background_hue(vec3f(0.16,0.72,0.36),frame.parameters.z); }
    if (p.y > wave2) { col = background_hue(vec3f(0.24,0.52,0.28),frame.parameters.z); }
    if(frame.parameters.x>0.5){
    // Original three rotating arrow arms, expressed as signed local tests.
    let pixel=(uv-0.5)*resolution;let size=min(resolution.x,resolution.y)*0.28;
    for(var layer=0;layer<2;layer++){let width=size*select(0.15,0.11,layer==1);let tint=select(vec3f(0.94,0.94,1.0),vec3f(60.0,110.0,255.0)/255.0,layer==1);
      for(var i=0;i<3;i++){let theta=time*0.7+f32(i)*6.2831853/3.0;let a=vec2f(cos(theta),sin(theta))*size*0.52;let b=vec2f(cos(theta+2.6),sin(theta+2.6))*size*0.52;let axis=normalize(b-a);let normal=vec2f(-axis.y,axis.x);let d=pixel-a;let along=dot(d,axis);let side=abs(dot(d,normal));let length=distance(a,b);let head=along-length;
       if((along>=0.0&&along<=length&&side<=width*0.5)||(head>=0.0&&head<=size*0.23&&side<=width*(1.0-head/(size*0.23)))){col=tint;}
      }
    }
    let theta=atan2(pixel.y,pixel.x);let edge=size*0.08*cos(3.14159265/40.0)/cos(fract(theta/(6.2831853/40.0))*(6.2831853/40.0)-3.14159265/40.0);
    if(length(pixel)<edge){col=mix(col,vec3f(230.0,245.0,255.0)/255.0,0.78);}
    }
    return vec4<f32>(col, 1.0);
}
