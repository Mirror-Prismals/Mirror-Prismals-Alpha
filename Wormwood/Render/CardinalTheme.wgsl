// Theme paint is selected per element. July retains the original ruby artwork.
// Both 2D paint and 3D baked images are unlit; no optical work runs here.
const THEME_ENABLED:bool=false;
const CARDINAL_STYLE_BASE:u32=65540u;
const CARDINAL_GLOBAL_BASE:u32=131076u;
fn cardinalRow(sprite:u32,slot:u32)->vec4<f32>{return bakedSprites.rows[CARDINAL_STYLE_BASE+sprite*8u+slot];}
fn cardinalIs2d(sprite:u32)->bool{return THEME_ENABLED&&cardinalRow(sprite,6u).y>0.5;}
fn cardinalIsClassic(sprite:u32)->bool{return THEME_ENABLED&&cardinalRow(sprite,6u).y>1.5;}
fn cardinalLogicalPixel()->f32{return bakedSprites.rows[CARDINAL_GLOBAL_BASE+25u].x;}
fn cardinalClassicDepth(mode:vec4<f32>)->f32{
 // Cardinal ButtonSystem: ordinary buttons use 10 px extrusion; transport uses 15.
 let transport=mode.y>=4.0&&mode.y<1028.0;
 let buttonDepth=select(10.0,15.0,transport)*(1.0-0.5*mode.z);
 let depth=select(select(12.0,6.0,mode.x==4.0),buttonDepth,mode.x==1.0);
 return depth*cardinalLogicalPixel();
}
fn cardinalBackground2d()->bool{return THEME_ENABLED&&bakedSprites.rows[CARDINAL_GLOBAL_BASE+23u].x>0.5;}
fn cardinalPiano2d()->bool{return THEME_ENABLED&&bakedSprites.rows[CARDINAL_GLOBAL_BASE+23u].y>0.5;}
// A fixed channel remap of already baked artwork, never a light/optical solve.
// Red chroma changes hue; neutral highlights and non-ruby hardware stay intact.
fn cardinalGemColor(rgb:vec3<f32>)->vec3<f32>{
 if(!THEME_ENABLED){return rgb;}
 let tint=bakedSprites.rows[CARDINAL_GLOBAL_BASE+24u];
 if(tint.w<=0.0){return rgb;}
 if(bakedSprites.rows[CARDINAL_GLOBAL_BASE+31u].z>0.5){
  // CandyShell's baked green/yellow pigment, with neutral gloss untouched.
  let neutral=min(rgb.r,min(rgb.g,rgb.b));let pigment=max(rgb.r,max(rgb.g,rgb.b))-neutral;
  return max(vec3<f32>(0.0),vec3<f32>(neutral)+pigment*tint.xyz);
 }
 let red=max(0.0,rgb.x-max(rgb.y,rgb.z));
 return max(vec3<f32>(0.0),rgb-vec3<f32>(red,0.0,0.0)+red*tint.xyz);
}
fn cardinalAnchor(index:f32)->vec2<f32>{
 if(index<0.5){return vec2<f32>(0.0);}if(index<1.5){return vec2<f32>(1.0,0.0);}
 if(index<2.5){return vec2<f32>(0.0,1.0);}if(index<3.5){return vec2<f32>(1.0);}return vec2<f32>(0.5);
}
// Exact anchor/warp/smoothstep equations from Cardinal Host.h's
// DawThemeGradientLogic::Sample; the old renderer sampled these on its mesh.
fn cardinalGradient(uv:vec2<f32>,a:vec3<f32>,b:vec3<f32>,g:vec4<f32>)->vec3<f32>{
 let warp=clamp(g.w,0.0,1.0);let u=uv.x;let v=uv.y;
 let p=uv+warp*0.105*vec2<f32>(sin(v*6.2831853+u*1.7),sin(u*6.2831853-v*1.3+0.8));
 let da=distance(p,cardinalAnchor(g.y));let db=distance(p,cardinalAnchor(g.z));
 var blend=da/max(0.0001,da+db)+warp*0.065*sin((u+v)*7.0+sin(u*4.0)*0.8);
 blend=clamp(blend,0.0,1.0);blend=blend*blend*(3.0-2.0*blend);return clamp(mix(a,b,blend),vec3<f32>(0.0),vec3<f32>(1.0));
}
fn cardinalMeter(y:f32,level:f32,family:u32)->vec3<f32>{
 let t=(min(floor(clamp(y,0.0,1.0)*60.0),59.0)+0.5)/60.0*5.0;
 let index=min(u32(floor(t)),4u);let a=bakedSprites.rows[CARDINAL_GLOBAL_BASE+4u+min(family,2u)*6u+index].xyz;
 let b=bakedSprites.rows[CARDINAL_GLOBAL_BASE+5u+min(family,2u)*6u+index].xyz;
 return mix(a,b,fract(t))*select(0.25,1.0,y<level);
}
fn cardinalIcon(uv:vec2<f32>,icon:f32)->bool{
 let p=(uv-0.5)*2.0;
 if(icon==0.0){return (p.x<0.0&&p.x > -0.55&&abs(p.y)<(p.x+0.55))||(p.x>=0.0&&p.x<0.55&&abs(p.y)<p.x);}
 if(icon==1.0){return max(abs(p.x),abs(p.y))<0.43;}
 if(icon==2.0){return dot(p,p)<0.22;}
 if(icon==3.0){return p.x > -0.35&&p.x<0.55&&abs(p.y)<(0.55-p.x)*0.65;}return false;
}

// Cardinal's original flat face and its two projected quads. These are
// display-color polygons, composited at the current panel positions.
fn cardinalClassicFragment(input:BakedVertex)->BakedFragment{
 let at=input.sprite*8u;
 let rect=bakedSprites.rows[at];
 let mode=bakedSprites.rows[at+3u];
 let size=2.0*rect.zw;
 let p=vec2<f32>(input.point.x-rect.x+rect.z,rect.y+rect.w-input.point.y);
 let bevel=cardinalClassicDepth(mode);
 let top=p.y<0.0 && p.y>=-bevel && p.x-p.y>=0.0 && p.x-p.y<=size.x;
 let left=p.x<0.0 && p.x>=-bevel && p.y-p.x>=0.0 && p.y-p.x<=size.y;
 let front=all(p>=vec2<f32>(0.0)) && all(p<=size);
 if(!front&&!top&&!left){discard;}

 // Where a horizontal bevel extends into a left-side front face, the
 // side panel owns the corner. Check both side slots for swapped layouts.
 if(!front&&mode.x==0.0&&mode.y<2.0){
  for(var side=0;side<2;side++){
   let base=112+side*40;
   let center=gemRow(base+2).xy;
   let halfSize=gemRow(base+3).xy;
   if(gemRow(base).x>0.0&&center.x<rect.x&&all(abs(input.point-center)<halfSize)){discard;}
  }
 }

 let color=cardinalRow(input.sprite,0u);
 let uv=clamp(p/max(size,vec2<f32>(0.0001)),vec2<f32>(0.0),vec2<f32>(1.0));
 let gradient=cardinalRow(input.sprite,3u);var base=color.xyz;
 if(gradient.x>0.5){base=cardinalGradient(uv,cardinalRow(input.sprite,1u).xyz,cardinalRow(input.sprite,2u).xyz,gradient);}
 var rgb=clamp(base+select(select(0.0,-0.03,left),0.10,top),vec3<f32>(0.0),vec3<f32>(1.0));
 rgb=cardinalPanelLights(cardinalFinish(rgb,uv,cardinalRow(input.sprite,4u),size/max(cardinalLogicalPixel(),0.000001)),uv,mode);
 if(mode.x==0.0&&mode.y==2.0&&mode.z>0.5){rgb=vec3<f32>(0.12+0.48*dot(rgb,vec3<f32>(0.2126,0.7152,0.0722)));}
 // Cardinal's timeline ruler geometry was drawn opaque.
 let alpha=select(color.a,1.0,mode.x==4.0);
 var paint=vec4<f32>(rgb*alpha,alpha);
 if(front&&mode.x==1.0){
  // The face already follows the shared -10 px press motion. The original
  // glyph moved only -7.5 px in X and +3.75 px down at full pressure.
  let uv=0.5+(p-size*0.5-vec2<f32>(2.5,3.75)*mode.z*cardinalLogicalPixel())/min(size.x,size.y);
  if(cardinalClassicTransportGlyph(uv,cardinalRow(input.sprite,6u).x)){
   let glyph=cardinalRow(input.sprite,5u);
   paint=vec4<f32>(glyph.rgb*glyph.a,glyph.a)+paint*(1.0-glyph.a);
  }
 }
 var output:BakedFragment;
 output.color=paint;
 output.depth=bakedDepth(bakedSprites.rows[at+1u].x);
 return output;
}

// Fixed display highlights, independent of scene lights and camera motion.
fn cardinalFinish(rgb:vec3<f32>,uv:vec2<f32>,effects:vec4<f32>,pixelSize:vec2<f32>)->vec3<f32>{
 var color=rgb;
 if(effects.y>0.0001){color*=1.0+cardinalGrain(uv*pixelSize,false)*effects.y*0.56;}
 let shine=exp(-pow((uv.y-0.18-uv.x*0.1)*mix(3.0,18.0,effects.w),2.0));
 color+=vec3<f32>(shine*effects.z*(0.12+effects.w*0.35));
 return clamp(color*(1.0+effects.x),vec3<f32>(0.0),vec3<f32>(1.0));
}
// Reuse the solid lower half of the baked metal clip. Mirroring its lower
// bevel supplies both edges without copying the clip's perforated top rail.
// Border widths stay fixed as panels resize; this only samples saved pixels.
fn cardinalMetal(image:vec4<f32>,grain:vec4<f32>,uv:vec2<f32>,size:vec2<f32>)->vec3<f32>{
 let cap=min(vec2<f32>(8.0),size*0.24);
 let p=clamp(uv,vec2<f32>(0.0),vec2<f32>(1.0))*size;
 var x=0.06+clamp((p.x-cap.x)/max(size.x-2.0*cap.x,0.001),0.0,1.0)*0.88;
 if(p.x<cap.x){x=p.x/cap.x*0.06;}
 else if(p.x>size.x-cap.x){x=0.94+(p.x-size.x+cap.x)/cap.x*0.06;}
 let edge=min(p.y,size.y-p.y);
 let interior=clamp((p.y-cap.y)/max(size.y-2.0*cap.y,0.001),0.0,1.0);
 let y=select(0.50+abs(interior-0.5)*0.60,1.0-clamp(edge/cap.y,0.0,1.0)*0.12,edge<cap.y);
 let finish=bubbleSample(u32(image.x),u32(image.y),u32(image.z),vec2<f32>(x,y)).rgb;
 // Fine grain has independent pixel coordinates: resizing never stretches it.
 let span=max(grain.yz-1.0,vec2<f32>(1.0));
 let mirrored=span-abs((p%(span*2.0))-span);
 let detail=bubbleSample(u32(grain.x),u32(grain.y),u32(grain.z),(mirrored+0.5)/grain.yz).rgb;
 return clamp(finish+(detail-vec3<f32>(128.0/255.0))*0.25,vec3<f32>(0.0),vec3<f32>(1.0));
}
fn cardinalFragment(input:BakedVertex)->BakedFragment{
 let at=input.sprite*8u;let rect=bakedSprites.rows[at];let mode=bakedSprites.rows[at+3u];
 let color=cardinalRow(input.sprite,0u);let g=cardinalRow(input.sprite,3u);let effects=cardinalRow(input.sprite,4u);let info=cardinalRow(input.sprite,6u);
 var uv=vec2<f32>((input.point.x-(rect.x-rect.z))/(2.0*rect.z),1.0-(input.point.y-(rect.y-rect.w))/(2.0*rect.w));
 if(mode.x==3.0&&bakedSprites.rows[at+6u].z>0.5){uv=vec2<f32>(uv.y,1.0-uv.x);}
 var rgb=color.xyz;
 let crystal=cardinalRow(input.sprite,7u);
 let metal=crystal.w< -0.5;
 if(metal){rgb=cardinalMetal(crystal,g,uv,2.0*rect.zw/max(cardinalLogicalPixel(),0.000001));}
 if(crystal.w>0.5){
  let sample=uv*crystal.y-0.5;let xy=vec2<i32>(floor(sample));let f=fract(sample);
  let a=cardinalCrystalPixel(crystal,xy);let b=cardinalCrystalPixel(crystal,xy+vec2<i32>(1,0));
  let c=cardinalCrystalPixel(crystal,xy+vec2<i32>(0,1));let d=cardinalCrystalPixel(crystal,xy+vec2<i32>(1,1));
  let pixel=mix(mix(a,b,f.x),mix(c,d,f.x),f.y);
  if(pixel.w<0.5){discard;}rgb=pixel.xyz;
 }
 if(!metal&&crystal.w<0.5&&g.x>0.5){rgb=cardinalGradient(uv,cardinalRow(input.sprite,1u).xyz,cardinalRow(input.sprite,2u).xyz,g);}
 // Cardinal original panels/buttons use a bright top (+.10) and dark left
 // (-.03) face. Keep logical-pixel bevel widths under resizing and high DPI.
 let pixel=2.0*gemRow(3).w/max(gemRow(8).y,1.0);
 let band=min(vec2<f32>(0.22),vec2<f32>(5.0*pixel)/(2.0*rect.zw));
 if(!metal&&crystal.w<0.5&&mode.x!=7.0&&mode.x!=6.0){if(uv.y<band.y){rgb=clamp(rgb+0.10,vec3<f32>(0.0),vec3<f32>(1.0));}else if(uv.x<band.x){rgb=clamp(rgb-0.03,vec3<f32>(0.0),vec3<f32>(1.0));}}
 if(info.w>0.5){let size=2.0*rect.zw;let radius=min(size.x,size.y)*0.5;let q=abs((uv-0.5)*size)-(size*0.5-radius);if(length(max(q,vec2<f32>(0.0)))+min(max(q.x,q.y),0.0)>radius){discard;}rgb=cardinalJelly(uv,2.0*rect.zw/pixel,rgb,mode.z);}
 if(mode.x==1.0){rgb*=1.0-0.14*mode.z;}
 if(info.z>0.5&&(mode.x==3.0||mode.x==8.0)){
  // The sprite includes its casing. Its 156 mm LED aperture retains the
  // packet's exact extent; paint the surrounding casing with the theme above.
  let placement=bakedSprites.rows[at+5u];let rotation=bakedSprites.rows[at+6u];
  var meterPoint=input.point;
  if(mode.x==3.0&&rotation.z>0.5){let d=meterPoint-rotation.xy;meterPoint=rotation.xy+vec2<f32>(-d.y,d.x);}
  let local=(meterPoint-placement.xy)/placement.zw;
  if(abs(local.x)<=0.005&&abs(local.y)<=0.078){
   var level=select(mode.z,mode.w,local.x>=0.0);var family=0u;
   if(mode.x==3.0){let instance=(i32(mode.y)-800000)/256;let record=gemMixerRecord(instance);let levels=gemRow(record+3);level=select(levels.z,levels.w,local.x>=0.0);family=u32(clamp(gemRow(record+5).z,0.0,2.0));}
   rgb=cardinalMeter((local.y+0.078)/0.156,level,family);
  }
 }
 if(mode.x==2.0||mode.x==12.0){let wave=gemTimelineWaveform(vec3<f32>(input.point,bakedSprites.rows[at+1u].x),vec3<f32>(0.0,0.0,1.0),i32(mode.y));if(wave.w>0.5){rgb=wave.xyz;}}
 if(mode.x==6.0){rgb*=bakedSprites.rows[at+6u].xyz;}
 if((mode.x==2.0||mode.x==4.0||mode.x==7.0)&&mode.z>0.5){rgb=mix(rgb,vec3<f32>(0.45,0.72,1.0),0.35);}
 if(cardinalIcon(uv,info.x)){rgb=cardinalRow(input.sprite,5u).xyz;}
 if(!metal&&crystal.w<0.5){rgb=cardinalPanelLights(rgb,uv,mode);
 rgb=cardinalFinish(rgb,uv,effects,2.0*rect.zw/pixel);}
 if(mode.x==0.0&&mode.y==2.0&&mode.z>0.5){rgb=vec3<f32>(0.12+0.48*dot(rgb,vec3<f32>(0.2126,0.7152,0.0722)));}
 var output:BakedFragment;output.color=vec4<f32>(rgb*color.w,color.w);output.depth=bakedDepth(bakedSprites.rows[at+1u].x);return output;
}

// Fixed, unlit candy-shell color equations ported from Cardinal UiJellyNote.h.
// This is the original 2D paint, not refraction or a runtime optical resolve.
fn cardinalJelly(uv:vec2<f32>,size:vec2<f32>,tint:vec3<f32>,pressed:f32)->vec3<f32>{
 let w=size.x;let h=size.y;let v=uv.y;let radius=min(w*0.46,h*0.28);
 let d=max(0.0,radius-min(v*h,h-v*h));let inset=radius-sqrt(max(0.0,radius*radius-d*d));
 let px=uv.x*w;if(px<inset||px>w-inset){discard;}
 let side=min(px,w-px);let end=1.0-smoothstep(0.0,radius*1.8,side);
 let edge=exp(-min(side,min(v*h,(1.0-v)*h))/1.2);
 let luminance=dot(tint,vec3<f32>(0.2126,0.7152,0.0722));
 let pigment=clamp(mix(vec3<f32>(luminance),tint,1.28),vec3<f32>(0.025),vec3<f32>(0.95));
 var color=pigment*(0.76+0.23*sin(v*3.14159265)-0.19*end-0.23*edge);
 let seam=0.43-0.13*end;let reflection=smoothstep(0.035,0.10,v)*(1.0-smoothstep(seam-0.025,seam+0.025,v));
 color=mix(color,vec3<f32>(0.97,0.985,1.0),reflection*(0.61-0.30*v)*(1.0-0.38*end)*select(1.0,0.72,pressed>0.5));
 let glint=exp(-pow((v-0.13)/0.048,2.0))*exp(-pow((px-radius*1.8)/max(8.0,min(w*0.30,55.0)),2.0));
 color=mix(color,vec3<f32>(1.0),glint*0.66);
 color+=pigment*exp(-pow((v-0.83)/0.12,2.0))*0.31*(1.0-0.65*end);
 let lip=exp(-pow((v-0.945)/0.022,2.0));return clamp(mix(color,mix(pigment,vec3<f32>(1.0),0.63),lip*0.7*(1.0-end)),vec3<f32>(0.0),vec3<f32>(1.0));
}

fn cardinalMirror(value:i32)->u32{let period=2046;let wrapped=((value%period)+period)%period;return u32(select(wrapped,period-wrapped,wrapped>=1024));}
fn cardinalGrain(p:vec2<f32>,background:bool)->f32{
 let x=cardinalMirror(i32(round(p.x)));let y=cardinalMirror(i32(round(p.y)));
 let word=bubbleImages.pixels[u32(bakedSprites.rows[CARDINAL_GLOBAL_BASE+23u].z)+y*1024u+x];let shift=select(0u,8u,background);
 return f32((word>>shift)&255u)/255.0-0.5;
}

fn cardinalCrystalPixel(spec:vec4<f32>,p:vec2<i32>)->vec4<f32>{
 let xy=vec2<u32>(clamp(p,vec2<i32>(0),vec2<i32>(i32(spec.y)-1)));
 let word=bubbleImages.pixels[u32(bakedSprites.rows[CARDINAL_GLOBAL_BASE+23u].w)+u32(spec.x)+xy.y*u32(spec.z)+xy.x];
 return vec4<f32>(f32(word&255u),f32((word>>8u)&255u),f32((word>>16u)&255u),f32(word>>24u))/255.0;
}

// User-authored 2D light shapes are unlit paint, independent of physical scene lighting.
fn cardinalPanelLights(rgb:vec3f,uv:vec2f,mode:vec4f)->vec3f {
 if(bakedSprites.rows[133156u].w>0.5){return rgb;}
 if(mode.x!=0.0||mode.y<0.0||mode.y>3.0){return rgb;}
 let base=133156u+u32(mode.y)*16u;let count=u32(bakedSprites.rows[base].x);var color=rgb;
 for(var i=0u;i<min(count,4u);i++){
  let pos=bakedSprites.rows[base+1u+i*3u];let light=bakedSprites.rows[base+2u+i*3u];let fixture=bakedSprites.rows[base+3u+i*3u];
  let direction=bakedSprites.rows[base+13u+i/2u];let azimuth=direction[(i%2u)*2u];let elevation=direction[(i%2u)*2u+1u];
  let projected=uv-pos.xy-vec2f(cos(azimuth),sin(azimuth))*cos(elevation)*0.12;
  let p=projected/max(pos.zw*0.5,vec2f(0.015));let c=cos(fixture.y);let s=sin(fixture.y);let q=vec2f(c*p.x+s*p.y,-s*p.x+c*p.y);
  let distance=select(length(q),max(abs(q.x),abs(q.y)),fixture.x>0.5);var mask=1.0;
  let tile=fract(q*max(fixture.w,1.0)*0.5)-0.5;
  if(fixture.z==1.0){mask=1.0-smoothstep(0.20,0.27,abs(tile.x));}
  if(fixture.z==2.0){mask=1.0-smoothstep(0.20,0.27,length(tile));}
  if(fixture.z==3.0){mask=smoothstep(0.04,0.08,abs(q.x))*smoothstep(0.04,0.08,abs(q.y));}
  let weight=(1.0-smoothstep(0.0,1.0,distance))*light.w*mask;color=mix(color,light.xyz,weight);
 }
 return color;
}
// One shared DAW-space rig. Cheap display lighting only; no runtime tracing.
fn paintedGlobalLight(paint:vec3f,point:vec2f,uv:vec2f)->vec3f{
 let position=vec3f(point,0.0);var illumination=vec3f(bakedSprites.rows[133156u].y);
 // Edge normals expose grazing/back lighting while keeping fixed baked relief.
 let edge=0.06;let tilt=vec2f(select(0.0,-0.7,uv.x<edge)+select(0.0,0.7,uv.x>1.0-edge),select(0.0,0.7,uv.y<edge)+select(0.0,-0.7,uv.y>1.0-edge));let normal=normalize(vec3f(tilt,1.0));
 for(var i=0u;i<min(u32(bakedSprites.rows[133156u].x),16u);i++){
  let at=133157u+i*5u;let source=bakedSprites.rows[at];let aimPoint=bakedSprites.rows[at+1u];let color=bakedSprites.rows[at+2u];let pattern=bakedSprites.rows[at+3u];
  let axis=normalize(aimPoint.xyz-source.xyz+vec3f(0.000001));let ray=position-source.xyz;let distance=max(length(ray),0.001);let direction=ray/distance;let cone=dot(direction,axis);let outer=cos(aimPoint.w*0.5);let inner=mix(outer,1.0,color.w);
  let beam=smoothstep(outer,inner,cone);let helper=select(vec3f(0.,0.,1.),vec3f(0.,1.,0.),abs(axis.z)>0.95);let right=normalize(cross(axis,helper));let up=cross(right,axis);let q=vec2f(dot(ray,right),dot(ray,up))/max(dot(ray,axis)*tan(aimPoint.w*0.5),0.001);let c=cos(pattern.x);let s=sin(pattern.x);let rotated=vec2f(c*q.x+s*q.y,-s*q.x+c*q.y);let tile=fract(rotated*pattern.z)-0.5;var mask=1.0;
  // Defocus integrates the projected pattern, independently of beam feather.
  mask=0.0;
  for(var sy=-2;sy<=2;sy++){for(var sx=-2;sx<=2;sx++){
   let samplePoint=rotated+vec2f(f32(sx),f32(sy))*pattern.w*0.16;
   let cell=fract(samplePoint*pattern.z)-0.5;var value=1.0;
   if(pattern.y==1.0){value=1.0-smoothstep(0.2,0.27,abs(cell.x));}
   if(pattern.y==2.0){value=1.0-smoothstep(0.2,0.27,length(cell));}
   if(pattern.y==3.0){value=smoothstep(0.03,0.07,abs(samplePoint.x))*smoothstep(0.03,0.07,abs(samplePoint.y));}
   let wx=select(select(1.,4.,abs(sx)==1),6.,sx==0);let wy=select(select(1.,4.,abs(sy)==1),6.,sy==0);mask+=value*wx*wy/256.;
  }}
  illumination+=color.rgb*source.w*beam*mask*max(dot(normal,-direction),0.0)/(1.0+distance*distance);
 }
 return clamp(paint*illumination,vec3f(0.),vec3f(1.));
}
