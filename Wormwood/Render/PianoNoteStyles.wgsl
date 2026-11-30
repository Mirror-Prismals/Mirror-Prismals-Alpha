// All note styles share the same note/bend coordinates and edit hit targets.
fn pianoStyledNote(input:BakedVertex)->BakedFragment {
 let at=input.sprite*8u;let mode=bakedSprites.rows[at+3u];let place=bakedSprites.rows[at+5u];let style=u32(bakedSprites.rows[CARDINAL_GLOBAL_BASE+29u].x);
 let t=clamp((input.point.x-place.x)/max(place.z,0.000001),0.0,1.0);let curve=gemRow(i32(mode.y));let bend=curve.x+t*(curve.y+t*(curve.z+t*curve.w));
 let p=vec2f(input.point.x-place.x,place.y+place.w*0.5-input.point.y+bend);let size=place.zw;let uv=p/max(size,vec2f(0.000001));
 let pixel=max(1.3/gemRow(8).y,0.000001);var rgb=cardinalRow(input.sprite,0u).rgb;
 if(style==1u){
  if(any(uv<vec2f(0.0))||any(uv>vec2f(1.0))){discard;}
  let image=bakedSprites.rows[CARDINAL_GLOBAL_BASE+30u];let edge=u32(image.y);let cap=min(0.48,size.y/size.x*0.5);var u=uv.x;
  if(u<cap){u=u/cap*0.22;}else if(u>1.0-cap){u=1.0-(1.0-u)/cap*0.22;}else{u=0.22+(u-cap)/(1.0-2.0*cap)*0.56;}
  let pos=vec2i(vec2f(u,1.0-uv.y)*f32(edge-1u));let a=bakedPixel(u32(image.x)+edge,edge,pos);if(a.w<0.5){discard;}
  let color=bakedPixel(u32(image.x),edge,pos);rgb=cardinalGemColor(select(gemDisplay(color.rgb),color.rgb,image.z>0.5));
  if(bakedSprites.rows[at+7u].z>0.5){rgb=cardinalRow(input.sprite,0u).rgb*max(max(rgb.r,rgb.g),rgb.b);}
 }else if(style==2u){
  let depth=min(size.y*0.2,3.0*pixel);let front=all(p>=vec2f(0.0))&&all(p<=size);let top=p.y<0.0&&p.y>=-depth&&p.x-p.y>=0.0&&p.x-p.y<=size.x;let left=p.x<0.0&&p.x>=-depth&&p.y-p.x>=0.0&&p.y-p.x<=size.y;if(!front&&!top&&!left){discard;}rgb=clamp(rgb+select(select(0.0,-0.03,left),0.10,top),vec3f(0.0),vec3f(1.0));
 }else{
  if(any(uv<vec2f(0.0))||any(uv>vec2f(1.0))){discard;}
  if(style==4u){rgb=cardinalJelly(uv,size/pixel,rgb,mode.z);}
  else{let radius=min(size.y*select(0.12,0.5,style==5u),size.x*0.5);let q=abs(p-size*0.5)-(size*0.5-radius);if(length(max(q,vec2f(0.0)))+min(max(q.x,q.y),0.0)>radius){discard;}if(uv.y<0.08){rgb=min(rgb+0.08,vec3f(1.0));}}
 }
 if(mode.z>0.5){rgb=mix(rgb,vec3f(0.6,0.8,1.0),0.25);}var out:BakedFragment;out.color=vec4f(rgb,1.0);out.depth=bakedDepth(bakedSprites.rows[at+1u].x);return out;
}
