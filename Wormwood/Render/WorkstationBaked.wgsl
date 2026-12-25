// Packed theme colors are unlit display values, independent of baked optics.
fn bakedIndicatorColor(index:u32,fallback:vec3<f32>)->vec3<f32>{
 if(!THEME_ENABLED && bakedSprites.rows[CARDINAL_GLOBAL_BASE+31u].w<0.5){return fallback;}
 let word=u32(bakedSprites.rows[CARDINAL_GLOBAL_BASE+31u][index]);
 return vec3<f32>(f32((word>>16u)&255u),f32((word>>8u)&255u),f32(word&255u))/255.0;
}
// AUTHOR POLICY: image composition ONLY. Offline artwork owns gem lighting.
// Do not add gemTrace, Fresnel, shadow/visibility, reflection/refraction or
// optical refresh work to either entry. Dynamic text and displays are unlit.
struct BakedImages {rows:array<vec4<f32>>};
struct BakedSprites {rows:array<vec4<f32>>};
@group(0) @binding(2) var<storage,read> bakedImages:BakedImages;
@group(0) @binding(3) var<storage,read> bakedSprites:BakedSprites;
struct BubbleImages {pixels:array<u32>};
@group(0) @binding(4) var<storage,read> themeImages:BubbleImages;
@group(0) @binding(5) var<storage,read> cameraFeed:BubbleImages;
@group(0) @binding(6) var<storage,read> noteFilm:BubbleImages;
struct BakedVertex {@builtin(position) position:vec4<f32>,@location(0) point:vec2<f32>,@location(1) @interpolate(flat) sprite:u32};
struct BakedFragment {@location(0) color:vec4<f32>,@builtin(frag_depth) depth:f32};
// Perspective placement changes image coordinates only; lighting stays baked.
fn computerPosition(p:vec2<f32>)->vec4<f32>{
 let a=bakedSprites.rows[65536u];if(a.w<0.5){return vec4<f32>(p,0.49,1.0);}
 let b=bakedSprites.rows[65537u];let c=bakedSprites.rows[65538u];let q=vec3<f32>(p,1.0);let w=dot(c.xyz,q);
 return vec4<f32>(dot(a.xyz,q),dot(b.xyz,q),0.49*w,w);
}
@vertex fn vs_baked_overlay(@builtin(vertex_index) index:u32)->VertexOutput{
 var o:VertexOutput;let p=appearance.vertices[index].position;o.screen=p.xy/p.w;
 o.position=computerPosition(o.screen);o.cameraData=appearance.vertices[index].data;return o;
}
@vertex fn vs_baked(@builtin(vertex_index) vertex:u32,@builtin(instance_index) instance:u32)->BakedVertex{
 let corners=array<vec2<f32>,6>(vec2<f32>(-1.0,-1.0),vec2<f32>(1.0,-1.0),vec2<f32>(1.0,1.0),vec2<f32>(-1.0,-1.0),vec2<f32>(1.0,1.0),vec2<f32>(-1.0,1.0));
 let at=instance*8u;
 let rect=bakedSprites.rows[at];
 let corner=corners[vertex];
 var p=rect.xy+corner*rect.zw;
 if(cardinalIsClassic(instance)){
  let bevel=cardinalClassicDepth(bakedSprites.rows[at+3u]);
  p+=vec2<f32>(select(0.0,-bevel,corner.x<0.0),select(0.0,bevel,corner.y>0.0));
 }
 var output:BakedVertex;output.position=computerPosition(vec2<f32>(p.x/gemRow(2).w,p.y/gemRow(3).w));output.point=p;output.sprite=instance;return output;
}
fn bakedDepth(z:f32)->f32{return clamp(0.49-z*0.01,0.0,0.4999);}
// Timeline projection may extend beneath panels when Fit Panels is off.
// Give it a separate depth band; source geometry and image sampling stay intact.
const TIMELINE_LAYER_BASE:u32=131108u;
fn bakedTimelineDepth(depth:f32)->f32{return 0.495+clamp(depth,0.0,0.4999)*0.008;}
// Material paint preserves the native transport glyph and press response.
fn materialButtonPaint(input:BakedVertex,paint:vec4f)->vec4f{
 let at=input.sprite*8u;let mode=bakedSprites.rows[at+3u];
 if(mode.x!=1.0 || mode.y<4.0 || mode.y>=1028.0){return paint;}
 let rect=bakedSprites.rows[at];var uv=(input.point-rect.xy)/rect.zw*vec2f(0.5,-0.5)+0.5;
 var glyph=false;
 if(cardinalIsClassic(input.sprite)){
  let size=rect.zw*2.0;let p=uv*size;
  uv=0.5+(p-size*0.5-vec2f(2.5,3.75)*mode.z*cardinalLogicalPixel())/min(size.x,size.y);
  glyph=cardinalClassicTransportGlyph(uv,cardinalRow(input.sprite,6u).x);
 }else{glyph=cardinalIcon(uv,cardinalRow(input.sprite,6u).x);}
 let shaded=vec4f(paint.rgb*(1.0-0.14*mode.z),paint.a);
 if(glyph){let ink=cardinalRow(input.sprite,5u);return vec4f(ink.rgb*ink.a,ink.a)+shaded*(1.0-ink.a);}
 return shaded;
}
// Approved ruby dye: use the exact original ruby artwork. Only saturation
// drains toward the ends, shaped by the dye's soft reflection. HSV value,
// neutral highlights, facets and coverage remain unchanged at every pixel.
// Normalized coordinates make the treatment independent of bar dimensions.
fn rubyTipPaint(uv:vec2f,ruby:vec3f,image:vec3f)->vec3f{
 let distanceToEnd=min(uv.x,1.0-uv.x);
 let endWeight=1.0-smoothstep(0.0,0.28,distanceToEnd);
 let x=1.0-abs(2.0*uv.x-1.0);
 let dye=bubbleSample(u32(image.x),u32(image.y),u32(image.z),vec2f(0.08+x*0.84,0.22+uv.y*0.56)).rgb;
 let pale=smoothstep(0.12,0.65,min(dye.r,min(dye.g,dye.b)));
 let drain=endWeight*(0.65+0.35*pale);
 let glassValue=max(ruby.r,max(ruby.g,ruby.b));
 return mix(ruby,vec3f(glassValue),drain);
}
// Material overrides decorate the housing only. Preserve both the live
// LED aperture and the bare-meter path, including rotated mixer copies.
fn meterAperture(input:BakedVertex,mode:vec4f)->bool{
 let lane=mode.x==8.0;
 let mixer=mode.x==3.0 && mode.y>=800000.0 && mode.y<853760.0 && ((i32(mode.y)-800000)/256)%3==2;
 if(!lane&&!mixer){return false;}
 let at=input.sprite*8u;let pose=bakedSprites.rows[at+5u];let rotation=bakedSprites.rows[at+6u];
 var point=input.point;
 if(mixer&&rotation.z>0.5){let d=point-rotation.xy;point=rotation.xy+vec2f(-d.y,d.x);}
 return all(abs((point-pose.xy)/pose.zw)<=vec2f(0.005,0.078));
}

// Stage lighting uses world space. Panel paint uses the coordinates of the
// owning panel, so a spot crosses a transport key without restarting on it.
fn bakedTransportLight(input:BakedVertex,pigment:vec3f,uv:vec2f)->vec3f{
 if(bakedSprites.rows[133156u].w>0.5){return paintedGlobalLight(pigment,input.point,uv);}
 if(bakedSprites.rows[133156u].x<=0.0){return pigment;}
 let panelUV=0.5+(input.point-gemRow(34).xy)/max(gemRow(35).xy,vec2f(0.000001))*vec2f(0.5,-0.5);
 return cardinalPanelLights(pigment,panelUV,vec4f(0.0));
}
@fragment fn fs_baked(input:BakedVertex)->BakedFragment{
 var result=bakedSprite(input);
 let role=bakedSprites.rows[input.sprite*8u+3u];
 let transport=role.x==1.0 && role.y>=4.0 && role.y<1028.0 && (u32(role.y)-4u)%256u==0u;
 var material=bakedSprites.rows[133237u+input.sprite];
 let geometry=u32(material.x)/16u;material.x=f32(u32(material.x)%16u);
 if(!meterAperture(input,role)){
 if(geometry==2u){
  let rect=bakedSprites.rows[input.sprite*8u];let radius=min(rect.z,rect.w)*0.16;let q=abs(input.point-rect.xy)-(rect.zw-radius);
  if(length(max(q,vec2f(0.0)))+min(max(q.x,q.y),0.0)>radius){discard;}
 }
 if(material.x>0.5){
  let rect=bakedSprites.rows[input.sprite*8u];let uv=clamp((input.point-rect.xy)/max(rect.zw,vec2f(0.000001))*vec2f(0.5,-0.5)+0.5,vec2f(0.0),vec2f(1.0));
  var pigment=result.color.rgb/max(result.color.a,0.00001);
  if(material.x==13.0){
   let grain=cardinalRow(input.sprite,7u);
   pigment=cardinalMetal(vec4f(material.yzw,0.0),grain,uv,rect.zw*2.0/max(cardinalLogicalPixel(),0.000001));
  }
  if(material.x==11.0){
   // Shared editable paint; geometry retains its authored coverage and relief.
   var relief=1.0;
   if(material.z>0.0&&!cardinalIsClassic(input.sprite)){let opaque=bubbleSample(u32(material.y),u32(material.z),u32(material.w),uv);if(opaque.a<0.01){discard;}relief=dot(opaque.rgb,vec3f(0.2126,0.7152,0.0722));}
   pigment=cardinalRow(input.sprite,0u).rgb;
   let gradient=cardinalRow(input.sprite,3u);
   if(gradient.x>0.5){pigment=cardinalGradient(uv,cardinalRow(input.sprite,1u).rgb,cardinalRow(input.sprite,2u).rgb,gradient);}
   if(cardinalIsClassic(input.sprite)){
    pigment=result.color.rgb/max(result.color.a,0.00001);
   }else if(bakedSprites.rows[133156u].w<0.5||bakedSprites.rows[133156u].z>0.5){pigment*=relief;}
  }
  var paintAlpha=result.color.a;
  if(material.x==9.0&&cardinalIsClassic(input.sprite)){
   // Geometry, coverage, depth and the exact logical-pixel extrusion are
   // already owned by cardinalClassicFragment. Only its paint changes here.
   let size=rect.zw*2.0;let p=vec2f(input.point.x-rect.x+rect.z,rect.y+rect.w-input.point.y);
   let bevel=cardinalClassicDepth(bakedSprites.rows[input.sprite*8u+3u]);
   // Select the corresponding point on the WHOLE solid image. Keep the
   // exact native front/top/left polygons and their 12 logical-pixel offset.
   let aspect=size.x/size.y;var authored=vec2f(256.0);
   let isButton=bakedSprites.rows[input.sprite*8u+3u].x==1.0;
   let authoredBevel=select(12.0,15.0,isButton);
   if(aspect<0.5){authored=vec2f(256.0,1024.0);}else if(aspect>2.0){authored=vec2f(1024.0,256.0);}
   if(isButton){authored=vec2f(128.0);}
   var q=p/size*authored;
   if(p.y<0.0){q=vec2f((p.x-p.y)/size.x*authored.x+p.y/bevel*authoredBevel,p.y/bevel*authoredBevel);}
   else if(p.x<0.0){q=vec2f(p.x/bevel*authoredBevel,(p.y-p.x)/size.y*authored.y+p.x/bevel*authoredBevel);}
   let sampleUV=(q+vec2f(authoredBevel))/(authored+vec2f(authoredBevel));
   let color=bubbleSample(u32(material.y),u32(material.z),u32(material.w),sampleUV);
   pigment=color.rgb;
  }else if((material.x==7.0||material.x==9.0)&&material.z>0.0){
   let baked=bubbleSample(u32(material.y),u32(material.z),u32(material.w),uv);
   if(baked.a<0.01){discard;}pigment=baked.rgb;paintAlpha=baked.a;
  }
  if(material.x==1.0){
   let tl=0.5+0.5*sin(vec3f(0.0,2.0,4.0));let tr=0.5+0.5*sin(vec3f(1.0,3.0,5.0));let br=0.5+0.5*sin(vec3f(2.0,4.0,6.0));let bl=0.5+0.5*sin(vec3f(3.0,5.0,7.0));
   if(uv.x>=uv.y){pigment=tl*(1.0-uv.x)+tr*(uv.x-uv.y)+br*uv.y;}else{pigment=tl*(1.0-uv.y)+br*uv.x+bl*(uv.y-uv.x);}
   let brightness=max(result.color.r,max(result.color.g,result.color.b))/max(result.color.a,0.00001);pigment*=clamp(brightness*1.4,0.25,1.5);
  }
  if(material.x==3.0||material.x==4.0||material.x==5.0||material.x==6.0){
   var sampleUV=uv;
   if(material.x==3.0){sampleUV=vec2f(0.08+uv.x*0.84,0.22+uv.y*0.56);}
   if(material.x==6.0){sampleUV=vec2f(0.08+uv.x*0.84,0.22+uv.y*0.56);}
   if(material.x==5.0){sampleUV=vec2f((58.0+uv.x*20.0)/1536.0,0.12+uv.y*0.76);}
   pigment=bubbleSample(u32(material.y),u32(material.z),u32(material.w),sampleUV).rgb;
   if(geometry==0u){let brightness=max(result.color.r,max(result.color.g,result.color.b))/max(result.color.a,0.00001);pigment*=clamp(brightness*1.5,0.30,1.7);}
  }
  if(material.x==2.0){
   let spec=bakedSprites.rows[input.sprite*8u+1u];let edge=u32(spec.w);let p=vec2i(vec2f(uv.x,1.0-uv.y)*f32(edge));let color=bakedPixel(u32(spec.z),edge,p);pigment=gemDisplay(color.rgb);
  }
  if(material.x==12.0){
   pigment=rubyTipPaint(uv,pigment,material.yzw);
  }
  // Baked pairs and the ruby dye already contain their finish. They still
  // pass through the shared transport lighting and timeline depth below.
  if(material.x!=12.0&&material.x!=7.0&&material.x!=9.0&&!(material.x==11.0&&cardinalIsClassic(input.sprite))){
   pigment=cardinalFinish(pigment,uv,cardinalRow(input.sprite,4u),rect.zw*2.0/max(cardinalLogicalPixel(),0.000001));
  }
  if(transport){
   pigment=bakedTransportLight(input,pigment,uv);
  }else if(material.x==11.0&&bakedSprites.rows[133156u].w>0.5){
   pigment=paintedGlobalLight(pigment,input.point,uv);
  }else if(!(material.x==11.0&&cardinalIsClassic(input.sprite))){
   pigment=cardinalPanelLights(pigment,uv,role);
  }
  if(material.x==11.0&&!cardinalIsClassic(input.sprite)){paintAlpha*=cardinalRow(input.sprite,0u).a;}
  result.color=materialButtonPaint(input,vec4f(pigment*paintAlpha,paintAlpha));
 }else if(role.x==0.0 && !cardinalIs2d(input.sprite)){
  let rect=bakedSprites.rows[input.sprite*8u];
  let uv=clamp((input.point-rect.xy)/max(rect.zw,vec2f(0.000001))*vec2f(0.5,-0.5)+0.5,vec2f(0.0),vec2f(1.0));
  let alpha=result.color.a;
  let rgb=cardinalFinish(result.color.rgb/max(alpha,0.00001),uv,cardinalRow(input.sprite,4u),rect.zw*2.0/max(cardinalLogicalPixel(),0.000001));
  result.color=vec4f(cardinalPanelLights(rgb,uv,role)*alpha,alpha);
 }else if(transport){
  let rect=bakedSprites.rows[input.sprite*8u];
  let uv=clamp((input.point-rect.xy)/max(rect.zw,vec2f(0.000001))*vec2f(0.5,-0.5)+0.5,vec2f(0.0),vec2f(1.0));
  let rgb=bakedTransportLight(input,result.color.rgb/max(0.00001,result.color.a),uv);
  result.color=vec4f(rgb*result.color.a,result.color.a);
 }
 }
 // Apply outlet state after the surface, for 2D, baked and custom finishes.
 if((role.x==1.0||role.x==19.0)&&role.y>=3332.0&&role.y<7428.0){
  let flags=u32(bakedSprites.rows[input.sprite*8u+6u].w+0.5);
  var rgb=result.color.rgb;
  if(role.x==19.0&&(flags&1u)!=0u){rgb=min(rgb*1.04,vec3f(result.color.a));}
  if((flags&4u)!=0u){rgb*=0.35;}
  if((flags&2u)!=0u){rgb=mix(rgb,vec3f(0.08,0.3,0.9)*result.color.a,0.35);}
  result.color=vec4f(rgb,result.color.a);
 }
 // Replacing the red/white mini-button artwork must not erase the latch.
 // Keep the chosen finish, with a contrasting status lamp on active keys.
 if(role.x==1.0 && role.w>0.5 && (material.x>0.5||cardinalIs2d(input.sprite))){
  let rect=bakedSprites.rows[input.sprite*8u];
  let delta=(input.point-rect.xy-rect.zw*vec2f(0.58,0.58))/max(0.000001,min(rect.z,rect.w));
  if(length(delta)<0.22){
   let lamp=select(vec3f(0.08,0.10,0.12),vec3f(0.32,1.0,0.75),length(delta)<0.16);
   result.color=vec4f(lamp,1.0);
  }
 }
 let noteMode=bakedSprites.rows[input.sprite*8u+3u];
 if(noteMode.x==7.0&&noteMode.w<0.0){
  let light=dot(result.color.rgb,vec3f(0.2126,0.7152,0.0722));
  result.color=vec4f(vec3f(light)*0.48,result.color.a*0.62);
 }
 if(bakedSprites.rows[TIMELINE_LAYER_BASE+input.sprite/4u][input.sprite%4u]>0.5){
  result.depth=bakedTimelineDepth(result.depth);
 }
 return result;
}

// The baked front surface is the protective window (material 131), not
// the spectrum behind it. Project the authored two 5mm lanes through that
// fixed artwork, then reuse the live palette/level calculation. No optics.
fn bakedMeterColor(point:vec3<f32>,spritePanel:i32,frontMaterial:i32)->vec4<f32>{
 // The disk coverage/material mask owns the aperture, including its edge pixels.
 // Never paint the display over the surrounding casing or its bevels.
 if(frontMaterial!=131){return vec4<f32>(0.0);}
 if(spritePanel<800000||spritePanel>=853760){return vec4<f32>(0.0);}
 let instance=(spritePanel-800000)/256;
 if(instance%3!=2){return vec4<f32>(0.0);}
 let local=(point-gemMixerTranslation(instance))/gemMixerScale(instance);
 if(abs(local.x)>0.005||abs(local.y)>0.078){return vec4<f32>(0.0);}
 let roles=gemRow(43157);let material=select(roles.x,roles.z,local.x>=0.0);
 return gemMixerMeterColor(point,800000+instance*256+i32(material));
}
fn bakedPixel(offset:u32,edge:u32,p:vec2<i32>)->vec4<f32>{let xy=clamp(p,vec2<i32>(0),vec2<i32>(i32(edge)-1));return bakedImages.rows[offset+u32(xy.y)*edge*2u+u32(xy.x)];}
// Offline reflected radiance was graded BEFORE alpha unpremultiplication.
// Composite E + (1-alpha)*background; preserve bright glints through clear film.
fn artworkPixel(film:bool,address:u32,width:u32,height:u32,p:vec2<i32>)->vec4<f32>{
 let xy=clamp(p,vec2<i32>(0),vec2<i32>(i32(width)-1,i32(height)-1));
 let index=address+u32(xy.y)*width+u32(xy.x);
 var word:u32;
 if(film){word=noteFilm.pixels[index];}else{word=themeImages.pixels[index];}
 let rgba=vec4<f32>(f32(word&255u),f32((word>>8u)&255u),f32((word>>16u)&255u),f32(word>>24u))/255.0;
 return rgba;
}
fn artworkSample(film:bool,address:u32,width:u32,height:u32,uv:vec2<f32>)->vec4<f32>{
 let p=uv*vec2<f32>(f32(width),f32(height))-0.5;let low=vec2<i32>(floor(p));let f=fract(p);
 return mix(mix(artworkPixel(film,address,width,height,low),artworkPixel(film,address,width,height,low+vec2<i32>(1,0)),f.x),
            mix(artworkPixel(film,address,width,height,low+vec2<i32>(0,1)),artworkPixel(film,address,width,height,low+vec2<i32>(1,1)),f.x),f.y);
}
fn bubbleSample(address:u32,width:u32,height:u32,uv:vec2<f32>)->vec4<f32>{
 return artworkSample(false,address,width,height,uv);
}
fn inkSrgbToLinear(c:vec3<f32>)->vec3<f32>{
 return select(c/12.92,pow((c+0.055)/1.055,vec3<f32>(2.4)),c>vec3<f32>(0.04045));
}
fn inkLinearToSrgb(c:vec3<f32>)->vec3<f32>{
 return select(c*12.92,1.055*pow(max(c,vec3<f32>(0.0)),vec3<f32>(1.0/2.4))-0.055,c>vec3<f32>(0.0031308));
}
// Fixed material responses keep the original gloss and the white porcelain.
// The original swatch bypasses recoloring, preserving its exact baked pixels.
fn liquidInteriorColor(original:vec3<f32>,image:vec4<f32>,uv:vec2<f32>,trackColor:f32)->vec3<f32>{
 let inkOverride=bakedSprites.rows[CARDINAL_GLOBAL_BASE+27u];
 let packed=u32(select(select(gemRow(253).w,-trackColor-1.0,trackColor<0.0),inkOverride.x,inkOverride.y>0.5));
 if(packed==0x371d2eu){return original;}
 let chosen=inkSrgbToLinear(gemPcmRgb(f32(packed)));
 let base=inkSrgbToLinear(gemPcmRgb(f32(0x371d2eu)));
 let width=u32(image.y);let height=u32(image.z);
 let black=bubbleSample(u32(image.w),width,height,uv);
 if(black.a<0.001){return original;}
 let white=bubbleSample(u32(image.w)+width*height,width,height,uv);
 let old=inkSrgbToLinear(original);
 let low=mix(inkSrgbToLinear(black.rgb),old,clamp(chosen/base,vec3<f32>(0.0),vec3<f32>(1.0)));
 let high=mix(old,inkSrgbToLinear(white.rgb),clamp((chosen-base)/(vec3<f32>(1.0)-base),vec3<f32>(0.0),vec3<f32>(1.0)));
 return mix(original,inkLinearToSrgb(select(low,high,chosen>base)),black.a);
}
fn trackHandleColor(original:vec3<f32>,encoded:f32)->vec3<f32>{
 let color=gemPcmRgb(-encoded-1.0);let peak=max(color.x,max(color.y,color.z));
 let brightness=max(original.x,max(original.y,original.z));
 let white=min(original.x,min(original.y,original.z))/max(brightness,0.0001);
 return mix(color/max(peak,0.25)*brightness,vec3<f32>(brightness),clamp(white*white,0.0,1.0));
}
// Shape coordinates for a fixed, offline-photographed ink response. This does
// not trace or evaluate lights. The existing waveform still owns all coverage.
fn liquidInkCoordinates(point:vec2<f32>,panel:i32)->vec3<f32>{
 let instance=(panel-700000)/16;
 if(panel<700000||instance>=i32(gemRow(248).x)){return vec3<f32>(0.5,0.5,0.0);}
 let at=gemTimelineInstanceRow(instance);let pose=gemRow(at);let size=gemRow(at+2);
 let p=(point-pose.xy)/pose.w+vec2<f32>(0.0,0.002);
 let base=i32(gemRow(251).w)+instance*1025;let mapping=gemRow(base);
 if(mapping.x<3.5||mapping.x>8.5||mapping.w<1.0){return vec3<f32>(0.5,0.5,0.0);}
 let position=clamp((mapping.y+p.x/size.x*mapping.z)*mapping.w-0.5,0.0,mapping.w-1.0);
 let b=i32(floor(position));let c=min(b+1,i32(mapping.w)-1);
 let before=gemRow(base+1+max(b-1,0)*2);let left=gemRow(base+1+b*2);
 let right=gemRow(base+1+c*2);let after=gemRow(base+1+min(c+1,i32(mapping.w)-1)*2);
 let column=clamp(i32(floor(position+0.5)),0,i32(mapping.w)-1);
 let columnPixels=size.x*pose.w*gemRow(8).y/max(gemRow(3).w*abs(mapping.z)*mapping.w,0.000001);
 let extrema=mix(gemRow(base+1+column*2),gemWaveCurve(before,left,right,after,fract(position)),smoothstep(1.0,3.0,columnPixels));
 let channel=select(1,0,p.y>0.0);let center=select(-0.0065,0.0065,channel==0);
 let pixel=2.0*gemRow(3).w/(gemRow(8).y*pose.w);
 let thickness=max(0.0125,pixel*0.5/0.0055);
 let lo=center+(extrema[channel*2]-thickness)*0.0055;
 let hi=center+(extrema[channel*2+1]+thickness)*0.0055;
 let top=hi-p.y<p.y-lo;let component=channel*2+select(0,1,top);
 let slope=(right[component]-left[component])*0.0055*abs(mapping.z)*mapping.w/max(size.x,0.000001);
 let direction=normalize(vec2<f32>(-slope,1.0))*select(-1.0,1.0,top);
 let edge=max(0.0,min(p.y-lo,hi-p.y));let half=max(pixel*0.25,(hi-lo)*0.5);
 let bevel=min(half,max(pixel*0.8,0.00004));
 let radial=clamp(1.0-edge/max(bevel,0.000001),0.0,0.96);
 let normal=direction*radial;
 return vec3<f32>(0.5+normal.x*0.49,0.5-normal.y*0.49,1.0-smoothstep(pixel,pixel*3.0,hi-lo));
}
// Display-color artwork from the approved studio. This lookup never evaluates
// floor lights, shadows or optics; camera/physical-screen sessions do not use it.
// White studio paper: reuse the approved fixed illumination variation, with
// a white display point. This is image grading, never per-frame lighting.
fn bakedPlainBackground(screen:vec2<f32>)->vec3<f32>{
 let theme=bakedSprites.rows[CARDINAL_GLOBAL_BASE+28u];
 if(theme.z>0.5&&!gemPianoActive()){return gemPcmRgb(theme.y);}
 let studio=bakedSprites.rows[65539u];
 let uv=clamp(vec2<f32>(screen.x*0.5+0.5,0.5-screen.y*0.5),vec2<f32>(0.0),vec2<f32>(1.0));
 let shade=bubbleSample(u32(studio.x),u32(studio.y),u32(studio.z),uv).xyz;
 return vec3<f32>(0.96)+0.12*(shade-vec3<f32>(0.60));
}
fn bakedStudioBackground(screen:vec2<f32>)->vec3<f32>{
 if(bakedSprites.rows[CARDINAL_GLOBAL_BASE+28u].x>0.5){return bakedPlainBackground(screen);}
 let studio=bakedSprites.rows[65539u];
 if(studio.w>0.5&&(!cardinalBackground2d()||bakedSprites.rows[CARDINAL_GLOBAL_BASE+28u].x>0.5)){
  let uv=clamp(vec2<f32>(screen.x*0.5+0.5,0.5-screen.y*0.5),vec2<f32>(0.0),vec2<f32>(1.0));
  return bubbleSample(u32(studio.x),u32(studio.y),u32(studio.z),uv).xyz;
 }
 return gemDisplay(gemRow(6).xyz*gemRow(5).xyz);
}
fn bakedSprite(input:BakedVertex)->BakedFragment{
 if(bakedSprites.rows[65536u].w>0.5 && (abs(input.point.x)>gemRow(2).w || abs(input.point.y)>gemRow(3).w)){discard;}
 let at=input.sprite*8u;let spec=bakedSprites.rows[at+1u];let clip=bakedSprites.rows[at+2u];let mode=bakedSprites.rows[at+3u];let placement=bakedSprites.rows[at+5u];
 if(any(input.point<clip.xy)||any(input.point>clip.zw)){discard;}
 var output:BakedFragment;
 // A bare meter is the same unlit LED display without its persistent casing.
 // This branch precedes both 2D theme paint and baked image sampling so neither
 // can reintroduce a frame, bevel or glass when the theme option is disabled.
 let mixerMeter=mode.x==3.0&&mode.y>=800000.0&&mode.y<853760.0&&((i32(mode.y)-800000)/256)%3==2;
 // Lane copies carry their relocated header flag with the sprite. The main
 // mixer header can be cleared independently when that panel is hidden.
 let bareMeter=select(gemRow(43158).z>0.5,bakedSprites.rows[at+6u].w>0.5,mode.x==8.0);
 if(bareMeter&&(mixerMeter||mode.x==8.0)){
  let rotation=bakedSprites.rows[at+6u];var point=input.point;
  if(mixerMeter&&rotation.z>0.5){let d=point-rotation.xy;point=rotation.xy+vec2<f32>(-d.y,d.x);}
  let local=(point-placement.xy)/placement.zw;
  if(abs(local.x)>0.005||abs(local.y)>0.078){discard;}
  var levels=mode.zw;var family=0u;
  if(mixerMeter){let record=gemMixerRecord((i32(mode.y)-800000)/256);levels=gemRow(record+3).zw;family=u32(clamp(gemRow(record+5).z,0.0,2.0));}
  let rgb=cardinalMeter((local.y+0.078)/0.156,select(levels.x,levels.y,local.x>=0.0),family);
  output.color=vec4<f32>(rgb,1.0);output.depth=bakedDepth(spec.x);return output;
 }
 // Routing hologram: unlit scattering only, with transmitted panel artwork.
 // Pixel-sized lines keep the same density language as the laser playhead.
 if(mode.x==31.0){
  let rect=bakedSprites.rows[at];let uv=(input.point-rect.xy)/rect.zw;
  let i=clamp(i32((uv.x*0.5+0.5)*mode.z),0,i32(mode.z)-1);
  let pair=gemRow(i32(mode.y)+i/2);let bounds=select(pair.xy,pair.zw,i%2==1)*0.8;
  let pixel=1.3/gemRow(8).y;
  if(uv.y<bounds.x || uv.y>max(bounds.y,bounds.x+pixel/rect.w)){discard;}
  let tile=fract(input.point/(pixel*7.0));
  let density=gemEngravedDensity(vec2<f32>(0.28,0.34)+tile*0.09,3,vec2<f32>(0.0),0.012,0);
  let alpha=clamp(0.35+density*5.0,0.0,1.0);
  output.color=vec4<f32>(gemDisplay(gemRow(214).xyz*2.0)*alpha,alpha);output.depth=bakedDepth(spec.x);return output;
 }
 if(mode.x==16.0){
  let rect=bakedSprites.rows[at];let state=-bakedSprites.rows[at+4u].w-5.0;
  let connected=state==1.0||state==3.0;let hovered=state>=2.0;
  let pixel=1.3/gemRow(8).y;
  let q=abs(input.point-rect.xy)/pixel;let halfSize=rect.zw/pixel-2.5;
  let edge=abs(max(q.x-halfSize.x,q.y-halfSize.y));
  let inside=max(q.x-halfSize.x,q.y-halfSize.y);
  let frame=exp(-2.0*edge*edge)*select(0.22,0.75,connected||hovered);
  let halo=exp(-0.35*edge*edge)*select(0.035,0.12,connected||hovered);
  let cross=min(length(vec2<f32>(q.x,max(q.y-3.0,0.0))),length(vec2<f32>(max(q.x-3.0,0.0),q.y)));
  // Toolbar cells carry text in the center instead of matrix crosspoints.
  let core=exp(-1.8*cross*cross)*select(0.0,1.8,connected&&mode.y==0.0);
  let grain=0.72+0.28*bakedLaserHash(floor(input.point/(pixel*0.7)));
  let scan=0.5+0.5*cos(input.point.y/pixel*2.1);
  let field=select(0.0,0.035*scan,connected&&inside<0.0);
  let emission=(frame+halo+core+field)*grain;
  if(emission<0.003){discard;}
  let alpha=clamp(emission*0.65,0.0,0.85);
  let identity=bakedSprites.rows[at+4u].xyz;
  let tint=select(identity,min(identity*1.15+0.06,vec3<f32>(1.0)),hovered);
  output.color=vec4<f32>(tint*emission,alpha);output.depth=bakedDepth(spec.x);return output;
 }
 if(mode.x==15.0){let ends=bakedSprites.rows[at+5u];let delta=ends.zw-ends.xy;let t=clamp(dot(input.point-ends.xy,delta)/max(dot(delta,delta),0.000000001),0.0,1.0);let d=length(input.point-(ends.xy+t*delta));let width=1.3/gemRow(8).y;let alpha=1.0-smoothstep(width*0.55,width,d);if(alpha<0.01){discard;}output.color=vec4<f32>(bakedSprites.rows[at+4u].xyz*alpha,alpha);output.depth=bakedDepth(spec.x);return output;}
 if(mode.x==14.0){let rect=bakedSprites.rows[at];let distance=length((input.point-rect.xy)/rect.zw);if(distance>1.0){discard;}let color=select(bakedSprites.rows[at+4u].xyz,vec3<f32>(0.035,0.03,0.035),distance<0.55);output.color=vec4<f32>(color,1.0);output.depth=bakedDepth(spec.x);return output;}
 if(mode.x==21.0){
  let ab=bakedSprites.rows[at+5u];let c=bakedSprites.rows[at+6u].xy;let p=input.point;
  let a=ab.xy;let b=ab.zw;
  let e0=(b.x-a.x)*(p.y-a.y)-(b.y-a.y)*(p.x-a.x);
  let e1=(c.x-b.x)*(p.y-b.y)-(c.y-b.y)*(p.x-b.x);
  let e2=(a.x-c.x)*(p.y-c.y)-(a.y-c.y)*(p.x-c.x);
  if(!(e0>=0.0&&e1>=0.0&&e2>=0.0)&&!(e0<=0.0&&e1<=0.0&&e2<=0.0)){discard;}
  let color=bakedSprites.rows[at+4u];
  output.color=vec4<f32>(color.xyz*color.w,color.w);output.depth=bakedDepth(spec.x);return output;
 }
 if(mode.x==13.0){output.color=vec4<f32>(bakedSprites.rows[at+4u].xyz,1.0);output.depth=bakedDepth(spec.x);return output;}
 if(mode.x==5.0){
  let em=(input.point-placement.xy)/spec.y;let footprint=2.0*gemRow(3).w/(gemRow(8).y*spec.y);
  // One front density layer is the composited lettering coverage. The old
  // three shifted layers represented depth inside refracting glass; projecting
  // all of them directly makes three displaced copies of every word. Never
  // restore their screen-space sum or add live optics to recover that depth.
  let density=gemEngravedDensity(em,i32(spec.z),vec2<f32>(0.0),footprint,0);
  var coverage=density;
  if(cardinalRow(input.sprite,6u).z>1.5){
   var edge=density;let step=footprint*1.5;
   edge=max(edge,gemEngravedDensity(em+vec2<f32>(step,0.0),i32(spec.z),vec2<f32>(0.0),footprint,0));
   edge=max(edge,gemEngravedDensity(em-vec2<f32>(step,0.0),i32(spec.z),vec2<f32>(0.0),footprint,0));
   edge=max(edge,gemEngravedDensity(em+vec2<f32>(0.0,step),i32(spec.z),vec2<f32>(0.0),footprint,0));
   edge=max(edge,gemEngravedDensity(em-vec2<f32>(0.0,step),i32(spec.z),vec2<f32>(0.0),footprint,0));coverage=max(0.0,edge-density*0.65);
  }
  var ink=gemDisplay(gemRow(214).xyz*2.0);
  if(cardinalIs2d(input.sprite)){ink=cardinalRow(input.sprite,0u).xyz;}
  if(bakedSprites.rows[at+4u].w>0.5){ink=bakedSprites.rows[at+4u].xyz;}
  let opacity=select(1.0,cardinalRow(input.sprite,0u).w,cardinalIs2d(input.sprite));
  let alpha=clamp(coverage*8.0,0.0,1.0)*opacity;if(alpha<0.003){discard;}
  output.color=vec4<f32>(ink*alpha,alpha);output.depth=bakedDepth(spec.x);return output;
 }
 // Version 6 can explicitly select a 2D audio clip; legacy presets retain metal.
 // Same 12-point downward chevron as the editor point handles: endpoints
 // (1.5,3.5), (6,9), (10.5,3.5), with a two-point round stroke.
 if(mode.x==17.0){
  let rect=bakedSprites.rows[at];
  let p=(input.point-rect.xy)/rect.zw;
  let a=vec2<f32>(-0.75,0.41666667);
  let b=vec2<f32>(0.0,-0.5);
  let c=vec2<f32>(0.75,0.41666667);
  let ab=b-a;let bc=c-b;
  let d=min(length(p-a-ab*clamp(dot(p-a,ab)/dot(ab,ab),0.0,1.0)),
            length(p-b-bc*clamp(dot(p-b,bc)/dot(bc,bc),0.0,1.0)));
  let aa=max(fwidth(d),0.001);
  let alpha=1.0-smoothstep(0.16666667-aa,0.16666667+aa,d);
  if(alpha<=0.0){discard;}
  output.color=vec4<f32>(bakedIndicatorColor(1u,vec3<f32>(1.0))*alpha,alpha);output.depth=bakedDepth(spec.x);return output;
 }
 // Glass is immutable Blender artwork. No live optics or backdrop capture.
 // Approved workflow objects: image sampling only, never live lighting.
 // Drum-pad LED colors and pressed illumination are independently baked
 // Blender variants, not lights. Sample them exactly like workflow objects.
 if(mode.x==19.0||mode.x==20.0){
  let b=bakedSprites.rows[at];let image=bakedSprites.rows[at+6u];
  let uv=vec2<f32>((input.point.x-b.x)/(2.0*b.z)+0.5,0.5-(input.point.y-b.y)/(2.0*b.w));
  let color=bubbleSample(u32(image.x),u32(image.y),u32(image.z),uv);
  if(color.a<0.005){discard;}
  output.color=vec4<f32>(color.rgb*color.a,color.a);output.depth=bakedDepth(spec.x);return output;
 }
 if(mode.x==18.0){
  let b=bakedSprites.rows[at];
  var uv=vec2<f32>((input.point.x-b.x)/(2.0*b.z)+0.5,0.5-(input.point.y-b.y)/(2.0*b.w));
  let image=bakedSprites.rows[at+6u];
  // Preserve rounded glass ends rather than stretching the entire photograph.
  let cap=min(0.25,b.w/b.z*0.7);
  if(uv.x<cap){uv.x=uv.x/cap*image.w;}
  else if(uv.x>1.0-cap){uv.x=1.0-(1.0-uv.x)/cap*image.w;}
  else{uv.x=image.w+(uv.x-cap)/(1.0-2.0*cap)*(1.0-2.0*image.w);}
  let color=bubbleSample(u32(image.x),u32(image.y),u32(image.z),uv);
  // The bake supplies coverage and reflection detail, not an opaque gray body.
  // Source-over transmits the actual panel color underneath (including ruby red).
  // Keep only a light body veil; brighter baked reflections retain more opacity.
  let reflection=max(color.r,max(color.g,color.b));
  let highlight=smoothstep(0.30,0.85,reflection);
  let alpha=color.a*(0.055+0.58*highlight);
  if(alpha<0.005){discard;}
  output.color=vec4<f32>(color.rgb*alpha,alpha);output.depth=bakedDepth(spec.x);return output;
 }
 if(mode.x==12.0&&mode.w<1.5&&cardinalIs2d(input.sprite)){return cardinalFragment(input);}
 // Approved metal is display-color artwork under every surrounding DAW theme.
 // This branch samples static pixels only; no lighting, reflection or recapture.
 if(mode.x==12.0){
  let bounds=bakedSprites.rows[at+4u];let local=(input.point-placement.xy)/placement.zw;
  var uv=vec2<f32>((local.x-bounds.x)/(bounds.z-bounds.x),1.0-(local.y-bounds.y)/(bounds.w-bounds.y));
  if(any(uv<vec2<f32>(0.0))||any(uv>vec2<f32>(1.0))){discard;}
  let image=bakedSprites.rows[at+6u];let perforation=bakedSprites.rows[at+7u];
  if(mode.w>3.5){
   // Cardinal AppendTapeStrip: flat magnetic face and two perforated rails.
   let size=(bounds.zw-bounds.xy)*placement.zw/max(gemRow(253).x,0.000001);let p=uv*size;var rgb=vec3f(0.55,0.38,0.24);
   let rail=clamp(size.y*0.19,5.0,10.0);let holeH=clamp(rail*0.5,2.8,5.0);let holeW=clamp(holeH*1.45,4.2,7.2);let pitch=clamp(holeW*2.25,10.0,17.0);let shadow=rgb*0.43;
   if(size.y>=18.0&&size.x>=12.0&&(p.y<rail||p.y>size.y-rail)){rgb*=0.72;let dx=abs((p.x-pitch*0.55+pitch*0.5)%pitch-pitch*0.5);let dy=min(abs(p.y-rail*0.5),abs(p.y-(size.y-rail*0.5)));let corner=min(1.5,holeH*0.28);if(dx<holeW*0.5&&dy<holeH*0.5&&dx+dy<holeW*0.5+holeH*0.5-corner&&p.x>1.0&&p.x<size.x-1.0){rgb=shadow;}}
   if(p.y<1.0){rgb=vec3f(0.55,0.38,0.24)*1.08+0.018;}if(p.y>size.y-1.0||p.x<1.0||p.x>size.x-1.0){rgb=shadow;}
   let z=spec.x+0.00045*spec.y;let wave=gemTimelineWaveform(vec3f(input.point,z),vec3f(0.0,0.0,1.0),i32(mode.y));if(wave.w>0.5){rgb=wave.xyz;if(gemRow(253).z>2.5){rgb=vec3f(0.10,0.07,0.09);}}
   output.color=vec4f(rgb,1.0);output.depth=bakedDepth(z);return output;
  }
  if(mode.w>1.5){
   // Keep the porcelain end caps at a stable physical width while clips resize.
   let cap=min(0.006,(bounds.z-bounds.x)*0.24);
   var x=0.06+clamp((local.x-bounds.x-cap)/max(bounds.z-bounds.x-2.0*cap,0.000001),0.0,1.0)*0.88;
   if(local.x<bounds.x+cap){x=(local.x-bounds.x)/max(cap,0.000001)*0.06;}
   else if(local.x>bounds.z-cap){x=0.94+(local.x-bounds.z+cap)/max(cap,0.000001)*0.06;}
   let paintUV=vec2f(x,uv.y);
   let color=bubbleSample(u32(image.x),u32(image.y),u32(image.z),paintUV);
   if(color.a<0.01){discard;}
   let z=spec.x+0.00045*spec.y;
   let wave=gemTimelineWaveform(vec3<f32>(input.point,z),vec3<f32>(0.0,0.0,1.0),i32(mode.y));
   var alpha=color.a;
   var rgb=color.rgb;
   if(mode.w>2.5){
    // Extend the baked white ceramic across the well, retaining its coverage.
    let interior=bubbleSample(u32(image.w),u32(image.y),u32(image.z),paintUV).a;
    let white=bubbleSample(u32(image.w)+u32(image.y)*u32(image.z),u32(image.y),u32(image.z),paintUV);
    rgb=mix(rgb,white.rgb,interior);
   }else{rgb=liquidInteriorColor(color.rgb,image,paintUV,spec.w);}
   if(gemRow(253).z>2.5&&wave.w>0.5&&x>0.065&&x<0.935&&uv.y>0.16&&uv.y<0.86){
    let coordinates=liquidInkCoordinates(input.point,i32(mode.y));
    let response=bubbleSample(u32(perforation.x),u32(perforation.y),u32(perforation.z),coordinates.xy);
    let glint=bubbleSample(u32(perforation.x),u32(perforation.y),u32(perforation.z),vec2<f32>(0.45,0.28));
    rgb=mix(response.rgb,glint.rgb,coordinates.z*0.22)*(vec3<f32>(0.85)+wave.rgb*0.15);
   }
   if(gemRow(253).z<2.5&&wave.w>0.5){let header=i32(gemRow(251).w)+(i32(mode.y)-700000)/16*1025;rgb=select(gemDisplay(wave.xyz),wave.xyz,gemRow(header).x>3.5);}
   if(wave.w>0.5){alpha=max(alpha,color.a);}
   if(alpha<0.01){discard;}
   if(mode.z>0.5&&(uv.y<0.12||uv.y>0.92)){rgb=mix(rgb,vec3<f32>(0.45,0.72,1.0),0.35);}
   output.color=vec4<f32>(rgb*alpha,alpha);output.depth=bakedDepth(z);return output;
  }
  // Color spans the clip once. Repeat ONLY a single hole's alpha mask, never
  // the photographed highlight, end frame, or RGB behind the perforations.
  // Exclude the baked end-frame halo so long strips retain one clean edge.
  let colorUV=vec2<f32>(mix(0.005,0.995,uv.x),uv.y);
  let color=bubbleSample(u32(image.x),u32(image.y),u32(image.z),colorUV);
  var alpha=color.w;
  if(uv.y<perforation.w){
   let holeUV=vec2<f32>(perforation.x+perforation.y*fract((local.x+spec.z)/perforation.z),uv.y);
   alpha=bubbleSample(u32(image.x),u32(image.y),u32(image.z),holeUV).w;
  }
  if(alpha<0.01){discard;}
  // Opt-in material study: same source waveform, same perforation mask.
  // Source-over tint is display transmission, not live optical tracing.
  if(mode.w>0.5){
   let z=spec.x+0.00045*spec.y;
   let wave=gemTimelineWaveform(vec3<f32>(input.point,z),vec3<f32>(0.0,0.0,1.0),i32(mode.y));
   let edge=min(min(uv.x,1.0-uv.x)/max(fwidth(uv.x),0.000001),min(uv.y,1.0-uv.y)/max(fwidth(uv.y),0.000001));
   var rim=1.0-smoothstep(0.6,1.6,edge);
   if(uv.y<perforation.w){
    let hole=vec2<f32>(perforation.x+perforation.y*fract((local.x+spec.z)/perforation.z),uv.y);
    let step=vec2<f32>(perforation.y/8.0,0.012);
    let a=bubbleSample(u32(image.x),u32(image.y),u32(image.z),hole+vec2<f32>(step.x,0.0)).w;
    let b=bubbleSample(u32(image.x),u32(image.y),u32(image.z),hole-vec2<f32>(step.x,0.0)).w;
    let c=bubbleSample(u32(image.x),u32(image.y),u32(image.z),hole+vec2<f32>(0.0,step.y)).w;
    let d=bubbleSample(u32(image.x),u32(image.y),u32(image.z),hole-vec2<f32>(0.0,step.y)).w;
    rim=max(rim,1.0-min(min(a,b),min(c,d)));
   }
   var opacity=(0.09+0.5*rim)*alpha;
   var tint=mix(vec3<f32>(0.65,0.76,0.78),vec3<f32>(0.94,0.98,1.0),rim);
   if(wave.w>0.5){
    // Keep original FFT RGB and source coverage; transmit the backdrop
    // through the colored glass without hue remapping or added outlines.
    let waveHeader=i32(gemRow(251).w)+(i32(mode.y)-700000)/16*1025;
    tint=select(gemDisplay(wave.xyz),wave.xyz,gemRow(waveHeader).x>3.5);
    opacity=0.62*alpha;
   }
   if(gemRow(253).z>2.5&&wave.w>0.5){let c=liquidInkCoordinates(input.point,i32(mode.y));let image=bakedSprites.rows[CARDINAL_GLOBAL_BASE+26u];tint=bubbleSample(u32(image.x),u32(image.y),u32(image.z),c.xy).rgb;opacity=alpha;}
   output.color=vec4<f32>(tint*opacity,opacity);output.depth=bakedDepth(z);return output;
  }
  var rgb=color.xyz*alpha;
  let z=spec.x+0.00045*spec.y;
  let wave=gemTimelineWaveform(vec3<f32>(input.point,z),vec3<f32>(0.0,0.0,1.0),i32(mode.y));
  if(wave.w>0.5){
   let waveHeader=i32(gemRow(251).w)+(i32(mode.y)-700000)/16*1025;
   rgb=select(gemDisplay(wave.xyz),wave.xyz,gemRow(waveHeader).x>3.5)*alpha;
  }
  if(gemRow(253).z>2.5&&wave.w>0.5){let c=liquidInkCoordinates(input.point,i32(mode.y));let ink=bakedSprites.rows[CARDINAL_GLOBAL_BASE+26u];rgb=bubbleSample(u32(ink.x),u32(ink.y),u32(ink.z),c.xy).rgb*alpha;}
  // Selection colors the metal, leaving diagnostic FFT ink readable.
  if(mode.z>0.5&&wave.w<=0.5){rgb=vec3<f32>(0.45,0.72,1.0)*max(rgb.x,max(rgb.y,rgb.z));}
  output.color=vec4<f32>(rgb,alpha);output.depth=bakedDepth(z);return output;
 }
 if(mode.x==7.0&&mode.w<0.5&&bakedSprites.rows[CARDINAL_GLOBAL_BASE+29u].x>0.5){return pianoStyledNote(input);}
 if(cardinalIs2d(input.sprite)){
  if(cardinalIsClassic(input.sprite)){return cardinalClassicFragment(input);}
  var result=cardinalFragment(input);
  if(mode.x==4.0&&mode.w<0.0&&cardinalRow(input.sprite,7u).w>=0.0){result.color=vec4<f32>(trackHandleColor(result.color.xyz/max(result.color.w,0.0001),mode.w)*result.color.w,result.color.w);}
  return result;
 }
 if(mode.x==7.0){
  let bounds=bakedSprites.rows[at+4u];let scale=placement.w/0.018;
  // Bend the persistent baked film by a cheap coordinate warp; no live optics.
  let t=clamp((input.point.x-placement.x)/placement.z,0.0,1.0);
  var offset=mode.y*t*t*(3.0-2.0*t);
  if(mode.w<0.5){let curve=gemRow(i32(mode.y));offset=curve.x+t*(curve.y+t*(curve.z+t*curve.w));}
  let p=(input.point-placement.xy-vec2<f32>(0.0,offset))/scale;let length=placement.z/scale;
  let cap=min(length*0.46,0.018*0.28);let sourceCap=min(bounds.x*0.46,0.018*0.28);
  var x=sourceCap+(p.x-cap)*(bounds.x-2.0*sourceCap)/max(length-2.0*cap,0.000000001);
  if(p.x<cap){x=p.x*sourceCap/max(cap,0.000000001);}
  else if(p.x>length-cap){x=bounds.x-(length-p.x)*sourceCap/max(cap,0.000000001);}
  let uv=vec2<f32>((x+bounds.y)/(bounds.x+2.0*bounds.y),1.0-(p.y-bounds.z)/(bounds.w-bounds.z));
  if(any(uv<vec2<f32>(0.0))||any(uv>vec2<f32>(1.0))){discard;}
  let images=bakedSprites.rows[at+6u];let timing=bakedSprites.rows[at+7u];let width=u32(timing.z);let height=u32(timing.w);
  let a=mix(artworkSample(true,u32(images.x),width,height,uv),artworkSample(true,u32(images.y),width,height,uv),timing.x);
  var color=a;
  if(timing.y>0.0){let b=mix(artworkSample(true,u32(images.z),width,height,uv),artworkSample(true,u32(images.w),width,height,uv),timing.x);color=mix(a,b,timing.y);}
  if(max(max(color.x,color.y),max(color.z,color.w))<=0.001){discard;}
  var rgb=color.xyz;
  if(mode.z>0.5){rgb=mix(rgb,vec3<f32>(0.45,0.6,1.0)*color.w,0.18);}
  // AgX was applied OFFLINE by Blender. No gemDisplay/optical evaluation here.
  output.color=vec4<f32>(rgb,color.w);output.depth=bakedDepth(spec.x);return output;
 }
 let bounds=bakedSprites.rows[at+4u];let rotation=bakedSprites.rows[at+6u];
 var samplePoint=input.point;
 if(mode.x==3.0&&rotation.z>0.5){let d=input.point-rotation.xy;samplePoint=rotation.xy+vec2<f32>(-d.y,d.x);}
 let local=(samplePoint-placement.xy)/placement.zw;
 var uv=(local-bounds.xy)/(bounds.zw-bounds.xy);
 // Fit the casing to the unchanged 156 mm LED strip, with 2 mm end rims.
 // This samples persistent artwork only; no lighting or asset refresh.
 if(mode.x==8.0||(mode.x==3.0&&mode.y>=800000.0&&mode.y<853760.0)){
  let instance=(i32(mode.y)-800000)/256;
  if(mode.x==8.0||instance%3==2){
   let y=abs(local.y);
   let sourceY=select(y,0.078+(y-0.078)*6.0,y>0.078);
   uv.y=(sign(local.y)*sourceY-bounds.y)/(bounds.w-bounds.y);
  }
 }
 let edge=u32(spec.w);let offset=u32(spec.z);
 // Keep panel bevels at their original thickness during layout resizing.
 // Artwork is sampled, never relit, even after movement has stopped.
 if(mode.x==0.0||mode.x==4.0){
  let size=(bounds.zw-bounds.xy);let oldBand=min(size*0.2,vec2<f32>(min(size.x,size.y)*0.2));
  let worldSize=size*placement.zw;let newBand=min(oldBand*min(placement.z,placement.w),worldSize*0.49);
  let center=placement.xy+(bounds.xy+bounds.zw)*0.5*placement.zw;let distance=abs(input.point-center);let inner=max(worldSize*0.5-newBand,vec2<f32>(0.000001));
  let originalInner=size*0.5-oldBand;
  let mapped=select(distance*originalInner/inner,originalInner+(distance-inner)*oldBand/max(newBand,vec2<f32>(0.000001)),distance>inner);
  uv=(sign(input.point-center)*mapped+size*0.5)/size;
 }
 if(any(uv<vec2<f32>(0.0))||any(uv>vec2<f32>(1.0))){discard;}
 let pixel=uv*f32(edge)-0.5;let nearest=vec2<i32>(floor(pixel+0.5));let auxiliary=bakedPixel(offset+edge,edge,nearest);
 if(auxiliary.w<0.5){discard;}
 let low=vec2<i32>(floor(pixel));let fraction=fract(pixel);
 var rgb=vec3<f32>(0.0);var sum=0.0;
 for(var y:i32=0;y<2;y++){for(var x:i32=0;x<2;x++){
  let texel=low+vec2<i32>(x,y);let c=bakedPixel(offset,edge,texel);let weight=select(1.0-fraction.x,fraction.x,x==1)*select(1.0-fraction.y,fraction.y,y==1)*c.w;rgb+=c.xyz*weight;sum+=weight;
 }}
 if(sum<=0.0){discard;}rgb/=sum;
 let z=spec.x+auxiliary.x*spec.y;let panel=i32(mode.y)+i32(auxiliary.y+0.5);let point=vec3<f32>(input.point,z);
 if(mode.x==2.0){let wave=gemTimelineWaveform(point,vec3<f32>(0.0,0.0,auxiliary.z),panel);if(wave.w>0.5){rgb=wave.xyz;}}
 // Cardinal meter colors are display colors: preserve the six-stop ramp and
 // 25% inactive fill without exposure, emission gain or AgX desaturation.
 var directMeter=false;
 if(mode.x==3.0){
  if(rotation.z>0.5&&rotation.w>1.5&&abs(local.x)<=0.005&&abs(local.y)<=0.078){let levels=bakedSprites.rows[at+7u];rgb=cardinalMeter((local.y+0.078)/0.156,select(levels.z,levels.w,local.x>=0.0),0u);directMeter=true;}
  else if(rotation.z<0.5){let meter=bakedMeterColor(point,i32(mode.y),i32(auxiliary.y+0.5));if(meter.w>0.5){rgb=meter.xyz;directMeter=true;}}
 }
 // Lane meter copies share the mixer's quantized six-stop display ramp.
 if(mode.x==8.0&&i32(auxiliary.y+0.5)==131){
  let meterPose=bakedSprites.rows[at+5u];
  let localPoint=(input.point-meterPose.xy)/meterPose.zw;
  let y=clamp((localPoint.y+0.078)/0.156,0.0,1.0);
  let t=(min(floor(y*60.0),59.0)+0.5)/60.0*5.0;
  let band=min(i32(floor(t)),4);let blend=t-f32(band);
  var a=vec3<f32>(0.0,0.0,1.0);var b=vec3<f32>(0.0,1.0,1.0);
  if(band==1){a=vec3<f32>(0.0,1.0,1.0);b=vec3<f32>(0.0,1.0,0.0);}
  if(band==2){a=vec3<f32>(0.0,1.0,0.0);b=vec3<f32>(1.0,1.0,0.0);}
  if(band==3){a=vec3<f32>(1.0,1.0,0.0);b=vec3<f32>(1.0,0.6509803921568628,0.0);}
  if(band==4){a=vec3<f32>(1.0,0.6509803921568628,0.0);b=vec3<f32>(1.0,0.0,0.0);}
  let fill=select(mode.z,mode.w,localPoint.x>=0.0);
  rgb=mix(a,b,blend)*select(0.25,1.0,y<fill);directMeter=true;
 }
 // Fixed control icons are baked into their individual disk images.
 if(mode.x==3.0&&rotation.z<0.5){let engraving=gemMixerEngraving(vec3<f32>(input.point,z+0.000001),vec3<f32>(0.0,0.0,-1.0),panel,10.0);rgb=engraving.xyz+engraving.w*rgb;}
 if(mode.x==1.0&&mode.y<1028.0){rgb*=1.0-0.14*mode.z;}
 if(mode.x==6.0){rgb*=bakedSprites.rows[at+6u].xyz;}
 var displayColor=rgb;if(!directMeter){if(bakedSprites.rows[at+7u].y<0.5||((mode.x==3.0||mode.x==8.0)&&i32(auxiliary.y+0.5)==131)){displayColor=gemDisplay(rgb);}if(bakedSprites.rows[at+7u].x>0.5){displayColor=cardinalGemColor(displayColor);}}
 // Paused browser: a display tint over fixed artwork, never an optical bake.
 if(mode.x==0.0&&mode.y==2.0&&mode.z>0.5){let grey=dot(displayColor,vec3<f32>(0.2126,0.7152,0.0722));displayColor=vec3<f32>(0.12+0.48*grey);}
 // Selection is a display tint of persistent artwork, never live optics.
 // Preserve facet brightness and waveform detail, with Cardinal's blue palette.
 if(mode.x==4.0&&mode.w<0.0){displayColor=trackHandleColor(displayColor,mode.w);if(mode.z>0.5){displayColor=min(displayColor*1.2,vec3<f32>(1.0));}}
 else if((mode.x==2.0||mode.x==4.0)&&mode.z>0.5){
  displayColor=vec3<f32>(0.45,0.72,1.0)*max(displayColor.x,max(displayColor.y,displayColor.z));
 }
 output.color=vec4<f32>(displayColor,1.0);output.depth=bakedDepth(z);return output;
}
// Display approximation of air scattering, not an emissive solid or live optics.
// References: rp-photonics.com/laser_beams.html and
// dev.shaders.orels.sh/docs/vfx/laser (density modulation; original code here).
// Suppress only the old solid beam, never its ruler, loop guides or drag handle.
fn bakedLaserBody(point:vec3<f32>)->bool{
 let mark=gemRow(252);let pixel=gemRow(253).x;
 return mark.w>0.5&&pixel>0.0&&point.y>=mark.y&&point.y<=mark.z&&abs(point.x-mark.x)<=pixel*0.8;
}
fn bakedLaserHash(cell:vec2<f32>)->f32{
 return fract(sin(dot(cell,vec2<f32>(127.1,311.7)))*43758.5453);
}
fn bakedLaserDensity(p:vec2<f32>)->f32{
 let cell=floor(p);let f=fract(p);let u=f*f*(3.0-2.0*f);
 return mix(mix(bakedLaserHash(cell),bakedLaserHash(cell+vec2<f32>(1.0,0.0)),u.x),
            mix(bakedLaserHash(cell+vec2<f32>(0.0,1.0)),bakedLaserHash(cell+vec2<f32>(1.0,1.0)),u.x),u.y);
}
// Quadratic B-spline over screen pixels. Adjacent columns share a unit
// of energy and their weighted center follows the unsnapped playhead.
fn bakedLaserWeight(d:f32)->f32{
 let outer=clamp(1.5-d,0.0,1.5);
 let inner=clamp(0.5-d,0.0,0.5);
 return 0.5*(outer*outer-3.0*inner*inner);
}
fn bakedLaserPlayhead(base:BakedFragment,point:vec3<f32>,pitch:f32)->BakedFragment{
 let mark=gemRow(252);let ruler=gemRow(250);let pixel=gemRow(253).x;
 if(mark.w<0.5||pixel<=0.0||point.y<mark.y||point.y>mark.z||point.x<ruler.x||point.x>ruler.y){return base;}
 let distance=abs(point.x-mark.x)/pitch;
 if(distance>=5.0){return base;}
 // The old marker's front is 0.0155 (+0.00005 overlay bias). Stay just
 // ahead of it while retaining occlusion by the higher handle/popup faces.
 let depth=select(bakedTimelineDepth(bakedDepth(0.0157)),bakedDepth(0.0157),gemPianoActive());
 if(depth>base.depth){return base;}
 // Density belongs to the air: a moving beam crosses this stable field.
 // It never bends, scrolls an energy texture, or has an opaque center.
 // Sample the same air along the beam for every contributing column.
 let beam=vec2<f32>(mark.x,point.y);
 let air=0.18+0.82*bakedLaserDensity(beam/(pixel*vec2<f32>(4.0,13.0)));
 let dust=bakedLaserDensity(beam/(pixel*vec2<f32>(1.7,2.3)));
 let t=clamp((mark.z-point.y)/max(mark.z-mark.y,pixel),0.0,1.0);
 let shaft=bakedLaserWeight(distance)*(0.9+0.2*t);
 let scatter=(0.95*shaft+0.012*exp(-2.0*distance*distance/2.25))*air*(0.65+0.7*dust);
 // The receiver is much brighter than the air path. Its small speckled
 // footprint ends the beam; there is no broad halo around the whole shaft.
 let endDistance=length(vec2<f32>(distance,(point.y-mark.y)/pixel-1.1));
 let grain=0.45+0.55*bakedLaserHash(floor(point.xy/(pixel*0.45)));
 let spot=4.0*exp(-2.0*endDistance*endDistance/2.56)*grain;
 let emission=bakedIndicatorColor(0u,vec3<f32>(1.0,0.0,0.0))*(scatter+spot);
 // Bounded transmission keeps the very thin red scatter readable on the
 // bright studio without a filled, fully opaque center. Only the receiver
 // can approach surface coverage; the air path always transmits background.
 let airCoverage=0.65*shaft*air;
 let receiverCoverage=0.9*(1.0-exp(-spot));
 let coverage=airCoverage+(1.0-airCoverage)*receiverCoverage;
 var result:BakedFragment;
 result.color=vec4<f32>(emission+base.color.xyz*(1.0-coverage),coverage+base.color.w*(1.0-coverage));
 result.depth=depth;return result;
}
@fragment fn fs_baked_overlay(input:VertexOutput)->BakedFragment{
 // Compute the raster pitch before divergent branches, including when
 // the workstation is projected onto the in-world monitor.
 let pitch=max(abs(dpdx(input.screen.x)*gemRow(2).x*gemRow(2).w+dpdx(input.screen.y)*gemRow(3).x*gemRow(3).w),1e-10);
 // The drum workspace has no timeline, mixer, or opaque panel overlay.
 if(gemRow(4041216).w>0.5){discard;}
 let origin=gemRow(1).xyz+gemRow(2).xyz*(input.screen.x*gemRow(2).w)+gemRow(3).xyz*(input.screen.y*gemRow(3).w);let direction=vec3<f32>(0.0,0.0,-1.0);
 if(gemPianoActive()){
  let piano=gemPianoHit(origin,direction,1e20);var color=bakedStudioBackground(input.screen);if(cardinalPiano2d()&&bakedSprites.rows[CARDINAL_GLOBAL_BASE+29u].z>0.5){color=bakedSprites.rows[CARDINAL_GLOBAL_BASE+1u].xyz;}var depth=0.4999;var alpha=1.0;
  if(bakedSprites.rows[CARDINAL_GLOBAL_BASE+29u].z<0.5&&bakedSprites.rows[CARDINAL_GLOBAL_BASE+29u].y<0.5){let studio=bakedSprites.rows[65539u];color=bakedPlainBackground(input.screen);}
  if(piano.panel>=950000){let keyColor=gemRow(4041232+(piano.panel-950000)*3+2);color=select(gemDisplay(keyColor.xyz),keyColor.xyz,keyColor.w>0.5);depth=bakedDepth((origin+direction*piano.distance).z);}
  else if(bakedSprites.rows[CARDINAL_GLOBAL_BASE+29u].y>0.5||(gemRow(9).z>0.5)){alpha=0.0;}
  let mark=gemTimelinePlayhead(origin,direction,1e20);if(mark.panel>=0&&!bakedLaserBody(origin)){color=gemDisplay(select(vec3<f32>(0.75,0.5,0.08),vec3<f32>(0.08,0.35,0.85),mark.panel==719998));depth=bakedDepth((origin+direction*mark.distance).z);alpha=1.0;}
  var result:BakedFragment;if(alpha==0.0){let ink=gemPianoOverlay(vec3f(0.0),input.screen);let transmission=gemPianoOverlay(vec3f(1.0),input.screen)-ink;result.color=vec4f(ink,clamp(1.0-transmission.x,0.0,1.0));}else{result.color=vec4<f32>(gemPianoOverlay(color,input.screen)*alpha,alpha);}result.depth=depth;return bakedLaserPlayhead(result,origin,pitch);
 }
 var hit=gemBottomSurfaceHit(origin,direction,1e20);var color=vec3<f32>(0.0);var opacity=1.0;var timeline=false;
 if(hit.panel>=0){color=gemBottomSurfaceColor(origin+direction*hit.distance);}
 let mark=gemTimelinePlayhead(origin,direction,hit.distance);if(hit.panel<0&&mark.panel>=0&&!bakedLaserBody(origin)){timeline=true;hit=mark;color=select(vec3<f32>(0.75,0.5,0.08),vec3<f32>(0.08,0.35,0.85),mark.panel==719998);}
 let drop=gemPluginDropMarker(origin,direction,hit.distance);if(drop.panel>=0){timeline=false;hit=drop;color=vec3<f32>(0.1,0.55,0.95);}
 var output:BakedFragment;output.color=vec4<f32>(0.0);output.depth=1.0;
 if(hit.panel>=0){output.color=vec4<f32>(gemDisplay(color)*opacity,opacity);output.depth=bakedDepth((origin+direction*hit.distance).z+0.00005);}
 if(timeline){output.depth=bakedTimelineDepth(output.depth);}
 output=bakedLaserPlayhead(output,origin,pitch);
 if(output.color.w<=0.0&&all(output.color.xyz<=vec3<f32>(0.0001))){discard;}
 return output;
}

// Sample the fixed illuminated studio for standalone DAW. Physical
// computer screens retain their dark backing instead of showing the theatre.
@fragment fn fs_baked_backdrop(input:VertexOutput)->BakedFragment{
 var output:BakedFragment;output.color=vec4<f32>(bakedStudioBackground(input.screen),1.0);
 if(bakedSprites.rows[CARDINAL_GLOBAL_BASE+28u].x>0.5){output.color=vec4f(bakedPlainBackground(input.screen),1.0);output.depth=0.4999;return output;}
 if(gemPianoActive()&&bakedSprites.rows[CARDINAL_GLOBAL_BASE+29u].z<0.5){let studio=bakedSprites.rows[65539u];let uv=vec2f(input.screen.x*0.5+0.5,0.5-input.screen.y*0.5);output.color=vec4f(bakedPlainBackground(input.screen),1.0);output.depth=0.4999;return output;}
 if(gemRow(9).x<0.0){
  // Plain retains the original baked studio shading, including on physical screens.
  if(gemRow(9).y<0.0){
   let uv=clamp(vec2<f32>(input.screen.x*0.5+0.5,0.5-input.screen.y*0.5),vec2<f32>(0.0),vec2<f32>(0.99999));
   let p=vec2<u32>(uv*vec2<f32>(512.0,288.0));let rgba=cameraFeed.pixels[p.y*512u+p.x];
   output.color=vec4<f32>(f32(rgba&255u),f32((rgba>>8u)&255u),f32((rgba>>16u)&255u),255.0)/255.0;
  }
 }
 if(cardinalBackground2d()&&bakedSprites.rows[CARDINAL_GLOBAL_BASE+28u].x<0.5&&!(gemRow(9).x<0.0&&gemRow(9).y<0.0)){output.color=bakedSprites.rows[CARDINAL_GLOBAL_BASE];
 let grain=bakedSprites.rows[CARDINAL_GLOBAL_BASE+22u].x;
 if(grain>0.0001){output.color=vec4<f32>(clamp(output.color.xyz*(1.0+cardinalGrain(input.screen*gemRow(8).xy,true)*grain*0.56),vec3<f32>(0.0),vec3<f32>(1.0)),output.color.w);}
 output.color=vec4<f32>(output.color.xyz*output.color.w,output.color.w);}output.depth=0.4999;return output;
}
