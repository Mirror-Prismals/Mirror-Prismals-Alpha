// Mirror VR mesh: independent unlit scenery; no runtime optical tracing.
struct Vertex { @builtin(position) position:vec4f, @location(0) color:vec3f };
fn hill(p:vec2f)->f32{return 1.4*sin(p.x*0.075)+2.1*sin(p.y*0.055)+0.6*sin(p.x*0.14+p.y*0.1);}
fn ground(p:vec2f)->f32{if(frame.parameters.x<0.5){return hill(p);}let r=length(p);return mix(-0.14,0.35,1.0-smoothstep(1.4,2.8,r));}
fn sky(h:f32)->vec3f{
 let day=mix(vec3f(0.7,0.93,1.0),vec3f(0.04,0.43,0.92),clamp(h,0.0,1.0));
 let sunset=mix(vec3f(1.0,0.64,0.42),vec3f(0.25,0.22,0.62),clamp(h,0.0,1.0));
 if(frame.parameters.y>0.75){return mix(vec3f(0.13,0.09,0.26),vec3f(0.015,0.025,0.09),clamp(h,0.0,1.0));}
 return select(day,sunset,frame.parameters.y>0.25);
}
fn corner(i:u32)->vec2f{switch i{case 0u:{return vec2f(0.,0.);}case 1u,4u:{return vec2f(1.,0.);}case 2u,3u:{return vec2f(0.,1.);}default:{return vec2f(1.,1.);}}}
@vertex fn background_vertex(@builtin(vertex_index) index:u32)->Vertex{
 var out:Vertex;
 if(index<3u){let uv=vec2f(f32((index<<1u)&2u),f32(index&2u));out.position=vec4f(uv*2.-1.,0.999999,1.);out.color=sky(uv.y*0.8+frame.forward.y*0.4);return out;}
 var p:vec3f;var color:vec3f;
 let n=index-3u;
 if(n<96u*96u*6u){
  let cell=n/6u;let uv=(vec2f(f32(cell%96u),f32(cell/96u))+corner(n%6u))/96.;
  let q=(uv-0.5)*2.;let xz=sign(q)*q*q*120.;let height=ground(xz);p=vec3f(xz.x,height,xz.y);
  if(frame.parameters.x<0.5){color=mix(vec3f(0.13,0.53,0.07),vec3f(0.53,0.88,0.13),clamp(0.55+height*0.08+0.1*sin(xz.y*0.2),0.,1.));}
  else{let ripple=sin(xz.x*1.2+frame.size_time.z*0.6)*sin(xz.y*1.1-frame.size_time.z*0.4);color=mix(vec3f(0.02,0.55,0.7)+ripple*0.025,vec3f(0.99,0.88,0.58),smoothstep(-0.1,0.15,height));}
 }else{
  let k=n-96u*96u*6u;let sphere=k/(16u*8u*6u);let face=(k%(16u*8u*6u))/6u;
  let uv=(vec2f(f32(face%16u),f32(face/16u))+corner(k%6u))/vec2f(16.,8.);
  let a=uv.x*6.283185;let b=uv.y*3.141593;let normal=vec3f(cos(a)*sin(b),cos(b),sin(a)*sin(b));
  let s=f32(sphere);let center=vec3f(sin(s*2.39996)*(6.+s*0.7),3.+fract(s*0.618)*13.+sin(frame.size_time.z*0.25+s)*0.5,cos(s*2.39996)*(6.+s*0.7));
  let enabled=select(0.,1.,f32(sphere)<frame.parameters.z*48.);
  p=center+normal*(0.25+fract(s*0.42)*0.65)*enabled;
  // Fixed pearlescent vertex palette, not reflective or refractive optics.
  color=vec3f(0.68,0.85,0.98)+normal*vec3f(0.18,0.1,0.02)+vec3f(0.08*sin(a*2.),0.,0.08*cos(b*3.));
 }
 var eye=frame.eye.xyz;eye.y+=ground(eye.xz)-ground(vec2f(0.));
 let d=p-eye;let depth=dot(d,frame.forward.xyz);let aspect=frame.size_time.x/frame.size_time.y;
 out.position=vec4f(dot(d,frame.right.xyz)/aspect/0.57735,dot(d,frame.up.xyz)/0.57735,depth*0.99999-0.0000495,depth);
 let fog=smoothstep(65.,115.,length(d));out.color=mix(color,sky(0.),fog);return out;
}
@fragment fn background_fragment(input:Vertex)->@location(0) vec4f{return vec4f(clamp(input.color,vec3f(0.),vec3f(1.)),1.);}
