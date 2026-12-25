"""Generate the shared native vegetation material and alpha-depth equations.

Color and sunlight depth use identical silhouettes. Leaf/petal geometry is
solid; only aggregate leaf sprays and distance grass tuft cards use cutouts.
No sky, clouds, terrain topology or workstation artwork is changed here.
"""
from pathlib import Path
import re
ROOT = Path(__file__).resolve().parents[1] / 'Procedures/Shaders'

MASK_GLSL = '''// BEGIN GENERATED PLANT COVERAGE
float plantEllipse(vec2 p,vec2 c,vec2 r){vec2 q=(p-c)/r;return 1.0-dot(q,q);}
float plantNeedles(vec2 uv,float kind,float phase){
 vec2 grid=kind<3.5?vec2(12.0,10.0):vec2(24.0,20.0);
 vec2 cell=floor(uv*grid);float seed=fract((cell.x+phase*19.17)*0.1031+(cell.y+phase*47.33)*0.11369);
 seed=fract(seed*(seed+33.33)*(seed+seed));
 vec2 q=fract(uv*grid)-0.5;q-=vec2(seed-0.5,fract(seed*17.0)-0.5)*0.5;
 float needle=-1.0;vec2 rotation=vec2(cos(seed*6.2831853),sin(seed*6.2831853));
 for(int j=0;j<5;j++){
  vec2 p=vec2(q.x*rotation.x-q.y*rotation.y,q.x*rotation.y+q.y*rotation.x);
  p/=vec2(0.47,kind<3.5?0.045:0.085);needle=max(needle,1.0-dot(p,p));
  rotation=vec2(rotation.x*0.86781918-rotation.y*0.49688014,rotation.x*0.49688014+rotation.y*0.86781918);
 }
 return min(plantEllipse(uv,vec2(0.5),vec2(0.50,0.47)),needle);
}
float plantSpray(vec2 uv,float seed,float cover){
 vec2 cell=floor(uv*vec2(7.0,6.0));vec2 q=fract(uv*vec2(7.0,6.0))-0.5;
 float h=fract((cell.x+seed*19.17)*0.1031+(cell.y+seed*47.33)*0.11369);
 h=fract(h*(h+33.33)*(h+h));float h2=fract(h*13.73+seed*0.37);
 if(h2>cover)return -1.0;
 q-=vec2(h-0.5,h2-0.5)*0.60;
 vec2 direction=normalize(vec2(h*2.0-1.0,0.35+h2));
 vec2 r=vec2(dot(q,direction),dot(q,vec2(-direction.y,direction.x)))/vec2(0.46*(0.8+0.2*h),0.36*(0.8+0.2*h2));
 float edge=plantEllipse(uv,vec2(0.5),vec2(0.50,0.48))+(h-0.5)*0.35;
 return min(1.0-dot(r,r),edge);
}
vec2 plantTuft(vec2 uv,float seed){
 // Irregular rooted blades bend through elliptical arcs and terminate at
 // independently chosen heights. Evaluate the clump, not a vertical grid.
 vec2 result=vec2(-1.0,0.5);
 for(int j=0;j<13;j++){
  float k=float(j),q=fract((k+seed*0.071)*0.1031);
  float a=fract(q*(q+33.33)*(q+q)),b=fract(a*17.17+0.31),c=fract(a*41.73+0.17);
  float root=0.5+(k/12.0-0.5)*0.42+(a-0.5)*0.05,bottom=0.012+0.075*b;
  float spread=(root-0.5)/0.27;float envelope=sqrt(max(1.0-spread*spread,0.0));
  float height=(0.30+0.63*c)*(0.62+0.38*envelope);
  float t=clamp((uv.y-bottom)/height,0.0,1.0);
  float lean=(root-0.5)*1.3+(b>0.5?1.0:-1.0)*(0.10+0.15*abs(b-0.5))+(fract(seed*0.037)-0.5)*0.12;
  lean=clamp(lean,0.03-root,0.97-root);
  float x=root+lean*(1.0-sqrt(max(1.0-t*t,0.0)))+(a-0.5)*0.12*t*(1.0-t);
  float width=(0.008+0.009*a)*sqrt(max(1.0-t,0.0))*(0.5+0.5*min(t*8.0,1.0));
  float coverage=min(width-abs(uv.x-x),min(uv.y-bottom,bottom+height-uv.y));
  if(coverage>result.x)result=vec2(coverage,a);
 }
 return result;
}
float plantCoverage(vec2 uv,float kind,float seed,float cover){
 if(kind>8.5&&kind<9.5)return plantTuft(uv,seed).x;
 if(kind>4.5&&kind<5.5)return min((1.0-uv.y)*0.48-abs(uv.x-0.5),min(uv.y,1.0-uv.y));
 if(kind>2.5&&kind<4.5)return plantNeedles(uv,kind,seed);
 if(kind>1.5&&kind<2.5)return plantSpray(uv,seed,cover);
 return 1.0; // Actual broadleaf outlines, solid blades, bark and authored plants.
}
// END GENERATED PLANT COVERAGE
'''

MASK_WGSL = '''// BEGIN GENERATED PLANT COVERAGE
fn plantEllipse(p:vec2<f32>,c:vec2<f32>,r:vec2<f32>)->f32{let q=(p-c)/r;return 1.0-dot(q,q);}
fn plantNeedles(uv:vec2<f32>,kind:f32,phase:f32)->f32{
 let grid=select(vec2<f32>(24.0,20.0),vec2<f32>(12.0,10.0),kind<3.5);
 let cell=floor(uv*grid);var seed=fract((cell.x+phase*19.17)*0.1031+(cell.y+phase*47.33)*0.11369);
 seed=fract(seed*(seed+33.33)*(seed+seed));
 var q=fract(uv*grid)-vec2<f32>(0.5);q-=vec2<f32>(seed-0.5,fract(seed*17.0)-0.5)*0.5;
 var needle=-1.0;var rotation=vec2<f32>(cos(seed*6.2831853),sin(seed*6.2831853));
 for(var j=0;j<5;j++){
  let p=vec2<f32>(q.x*rotation.x-q.y*rotation.y,q.x*rotation.y+q.y*rotation.x)/vec2<f32>(0.47,select(0.085,0.045,kind<3.5));
  needle=max(needle,1.0-dot(p,p));
  rotation=vec2<f32>(rotation.x*0.86781918-rotation.y*0.49688014,rotation.x*0.49688014+rotation.y*0.86781918);
 }
 return min(plantEllipse(uv,vec2<f32>(0.5),vec2<f32>(0.50,0.47)),needle);
}
fn plantSpray(uv:vec2<f32>,seed:f32,cover:f32)->f32{
 let cell=floor(uv*vec2<f32>(7.0,6.0));var q=fract(uv*vec2<f32>(7.0,6.0))-vec2<f32>(0.5);
 var h=fract((cell.x+seed*19.17)*0.1031+(cell.y+seed*47.33)*0.11369);
 h=fract(h*(h+33.33)*(h+h));let h2=fract(h*13.73+seed*0.37);
 if h2>cover{return -1.0;}
 q-=vec2<f32>(h-0.5,h2-0.5)*0.60;
 let direction=normalize(vec2<f32>(h*2.0-1.0,0.35+h2));
 let r=vec2<f32>(dot(q,direction),dot(q,vec2<f32>(-direction.y,direction.x)))/vec2<f32>(0.46*(0.8+0.2*h),0.36*(0.8+0.2*h2));
 let edge=plantEllipse(uv,vec2<f32>(0.5),vec2<f32>(0.50,0.48))+(h-0.5)*0.35;
 return min(1.0-dot(r,r),edge);
}
fn plantTuft(uv:vec2<f32>,seed:f32)->vec2<f32>{
 var result=vec2<f32>(-1.0,0.5);
 for(var j=0;j<13;j++){
  let k=f32(j);let q=fract((k+seed*0.071)*0.1031);
  let a=fract(q*(q+33.33)*(q+q));let b=fract(a*17.17+0.31);let c=fract(a*41.73+0.17);
  let root=0.5+(k/12.0-0.5)*0.42+(a-0.5)*0.05;let bottom=0.012+0.075*b;
  let spread=(root-0.5)/0.27;let envelope=sqrt(max(1.0-spread*spread,0.0));
  let height=(0.30+0.63*c)*(0.62+0.38*envelope);
  // Coverage is the minimum of the horizontal and vertical margins.
  // Outside the blade even the widest bend cannot cover this fragment.
  let vertical=min(uv.y-bottom,bottom+height-uv.y);
  if vertical<0.0{continue;}
  let t=clamp((uv.y-bottom)/height,0.0,1.0);
  var lean=(root-0.5)*1.3+select(-1.0,1.0,b>0.5)*(0.10+0.15*abs(b-0.5))+(fract(seed*0.037)-0.5)*0.12;
  lean=clamp(lean,0.03-root,0.97-root);
  let x=root+lean*(1.0-sqrt(max(1.0-t*t,0.0)))+(a-0.5)*0.12*t*(1.0-t);
  let width=(0.008+0.009*a)*sqrt(max(1.0-t,0.0))*(0.5+0.5*min(t*8.0,1.0));
  let coverage=min(width-abs(uv.x-x),vertical);
  if coverage>result.x{result=vec2<f32>(coverage,a);}
 }
 return result;
}
fn plantCoverage(uv:vec2<f32>,kind:f32,seed:f32,cover:f32)->f32{
 if kind>8.5&&kind<9.5{return plantTuft(uv,seed).x;}
 if kind>4.5&&kind<5.5{return min((1.0-uv.y)*0.48-abs(uv.x-0.5),min(uv.y,1.0-uv.y));}
 if kind>2.5&&kind<4.5{return plantNeedles(uv,kind,seed);}
 if kind>1.5&&kind<2.5{return plantSpray(uv,seed,cover);}
 return 1.0;
}
// END GENERATED PLANT COVERAGE
'''

LIGHT_GLSL = '''// BEGIN GENERATED PLANT LIGHTING
vec3 plantLinear(vec3 c){return pow(max(c,vec3(0.0)),vec3(2.2));}
vec3 plantDisplay(vec3 c){
 c=max(c,vec3(0.0));vec3 shoulder=vec3(1.0)-0.2*exp(-(c-0.8)/0.2);
 return pow(mix(c,shoulder,step(vec3(0.8),c)),vec3(1.0/2.2));
}
vec3 barkProfile(vec2 uv,float frequency){
 float w0=uv.y*2.3+uv.x*7.0,w1=uv.y*6.1-uv.x*39.0;
 float phase=6.2831853*(uv.x*frequency+0.14*sin(w0)+0.055*sin(w1));
 float ridge=0.5+0.5*cos(phase);float dh=-6.2831853*sin(phase)*ridge;
 return vec3(ridge*ridge,dh*(frequency+0.98*cos(w0)-0.715*cos(w1)),dh*(0.322*cos(w0)+0.3355*cos(w1)));
}
// Dry leaf relief is authored in metres: a raised midrib and shallow veins.
vec3 dryLeafProfile(vec2 uv){
 float x=uv.x-0.5,y=uv.y;float mid=exp(-x*x*900.0);
 float phase=6.2831853*(y*8.0-abs(x)*4.0),wave=0.5+0.5*cos(phase);
 float wave2=wave*wave,vein=wave2*wave2,derivative=-2.0*wave2*wave*sin(phase);
 float envelope=1.0-y*0.7;
 return vec3(mid*0.00045+vein*envelope*0.00012,
  -0.81*x*mid+derivative*(-25.1327412*sign(x))*envelope*0.00012,
  derivative*50.2654824*envelope*0.00012-vein*0.000084);
}
vec3 plantIllumination(vec3 albedo,vec3 n,vec3 view,vec3 light,float roughness,float transmission,float occlusion,float visibility){
 float nl=max(dot(n,light),0.0),nv=max(dot(n,view),0.025);
 vec3 hv=light+view;vec3 h=dot(hv,hv)>0.000001?normalize(hv):n;
 float nh=max(dot(n,h),0.0),vh=max(dot(view,h),0.0);
 float rough=clamp(roughness,0.38,0.98),a=rough*rough,a2=a*a;
 float denominator=nh*nh*(a2-1.0)+1.0;
 float D=a2/max(3.14159265*denominator*denominator,0.0001);
 float k=(rough+1.0)*(rough+1.0)*0.125;
 float G=(nl/(nl*(1.0-k)+k))*(nv/(nv*(1.0-k)+k));
 vec3 F=vec3(0.035)+vec3(0.965)*pow(1.0-vh,5.0);
 vec3 specular=F*(D*G/max(4.0*nl*nv,0.001));
 float through=max(dot(-n,light),0.0)*clamp(transmission,0.0,0.8);
 through*=0.55+0.45*pow(max(dot(-view,light),0.0),3.0);
 vec3 direct=(albedo*(vec3(1.0)-F)*nl+specular*nl+albedo*vec3(1.0,0.96,0.80)*through);
 float hemisphere=dot(n,normalize(worldUp))*0.5+0.5;
 vec3 sky=mix(vec3(0.42,0.39,0.30),vec3(0.80,0.92,1.12),hemisphere);
 float ao=pow(clamp(occlusion,0.02,1.0),1.55);
 vec3 ambient=albedo*pow(max(ambientColor,vec3(0.0)),vec3(1.4))*1.25*sky*ao;
 return ambient+direct*plantLinear(sunColor)*1.6*visibility;
}
void main(){
 vec3 dx=dFdx(worldPosition),dy=dFdy(worldPosition);
 vec2 ux=dFdx(leafUV),uy=dFdy(leafUV);float footprint=max(length(ux),length(uy));
 vec2 tuft=vec2(1.0);float coverage;
 if(materialKind==9.0){tuft=plantTuft(leafUV,barkRidges);coverage=tuft.x;}
 else coverage=plantCoverage(leafUV,materialKind,(materialKind>1.5&&materialKind<4.5)?material.z:barkRidges,material.y);
 if(coverage<0.0)discard;
 vec3 n=normalize(surfaceNormal),base=baseColor;float roughness=material.z,transmission=material.y;
 if(materialKind==9.0)base*=mix(vec3(0.88,0.94,0.80),vec3(1.05,1.02,0.91),tuft.y);
 if(materialKind<0.5){
  vec3 ridge=barkProfile(leafUV,mod(barkRidges,1000.0));float det=ux.x*uy.y-ux.y*uy.x;
  if(abs(det)>0.0000000001){
   vec3 tangent=(dx*uy.y-dy*ux.y)/det,bitangent=(-dx*uy.x+dy*ux.x)/det;
   vec2 slope=clamp(ridge.yz*0.0025/vec2(max(length(tangent),0.025),max(length(bitangent),0.025)),vec2(-0.60),vec2(0.60));
   n=normalize(n-normalize(tangent)*slope.x-normalize(bitangent)*slope.y);
  }
  int tile=clamp(int(floor(barkRidges/1000.0)),8,12);
  vec3 mottling=clamp(woodlandSample(tile,leafUV,footprint)/max(woodlandAverage(tile),vec3(0.01)),vec3(0.70),vec3(1.35));
  base=base*mottling*(0.76+0.34*ridge.x);roughness=clamp(roughness+(ridge.x-0.5)*0.08,0.74,0.98);
 }
 if(materialKind>0.5&&!(materialKind>5.5&&materialKind<6.5)&&!gl_FrontFacing)n=-n;
 if(materialKind>5.5&&materialKind<6.5){
  vec4 surface=treeSurface(leafUV,barkRidges,material.y,treeLod(ux,uy));if(surface.a<0.1)discard;
  float det=ux.x*uy.y-ux.y*uy.x;
  if(abs(det)>0.0000000001){
   vec3 right=normalize((dx*uy.y-dy*ux.y)/det),up=normalize((-dx*uy.x+dy*ux.x)/det);
   vec3 local=surface.rgb*2.0-1.0;n=normalize(right*local.x+up*local.y+n*local.z);
  }
  if(surface.a>0.75){base=treeWood(barkRidges);transmission=0.0;}else{transmission=0.42;}
 }
 if(materialKind>0.5&&materialKind<5.5){
  int tile=int(round(materialKind))-1;vec4 tex=vegetationSurface(tile,leafUV,footprint);
  vec3 modulation=clamp(tex.rgb/max(vegetationSurfaceMean(tile).rgb,vec3(0.01)),vec3(0.55),vec3(1.45));
  base*=modulation;roughness=clamp(mix(roughness,tex.a,0.30)-0.12,0.38,0.80);
 }
 if(materialKind==7.0){vec4 tex=vegetationSurface(int(round(barkRidges)),leafUV,footprint);base=tex.rgb;roughness=tex.a;}
 if(materialKind>1.5&&materialKind<2.5){roughness=0.56;transmission=0.42;}
 if(materialKind>2.5&&materialKind<4.5)roughness=0.60;
 if(materialKind==10.0){
  float detail=1.0-smoothstep(0.015,0.07,footprint);
  vec3 relief=dryLeafProfile(leafUV);float det=ux.x*uy.y-ux.y*uy.x;
  if(abs(det)>0.0000000001){
   vec3 tangent=(dx*uy.y-dy*ux.y)/det,bitangent=(-dx*uy.x+dy*ux.x)/det;
   vec2 slope=clamp(relief.yz*detail/vec2(max(length(tangent),0.025),max(length(bitangent),0.025)),vec2(-0.32),vec2(0.32));
   n=normalize(n-normalize(tangent)*slope.x-normalize(bitangent)*slope.y);
  }
  float blotch=sin(leafUV.x*19.0+sin(leafUV.y*23.0))*sin(leafUV.y*31.0+leafUV.x*9.0);
  float weathering=sin(leafUV.x*47.0-leafUV.y*39.0)*sin(leafUV.y*51.0);
  base*=1.0+detail*(0.13*blotch+0.045*weathering-0.035);
  base=mix(base,base*vec3(0.87,0.92,1.02),detail*max(blotch,0.0)*0.3);
  roughness=clamp(roughness+detail*blotch*0.05,0.78,0.98);
 }
 // Thin grass ribbons stand in for a rounded bundle of blade surfaces.
 // Their upward lobe and weaker ambient self-occlusion prevent an edge-on
 // mathematical plane from turning the whole crown black beneath a noon sky.
 float occlusion=material.w;
 if(materialKind>=8.0&&materialKind<=9.0){
  n=normalize(n+normalize(worldUp)*0.65);
  occlusion=0.55+0.45*clamp(occlusion,0.0,1.0);
 }
 vec3 view=normalize(-worldPosition),light=normalize(sunDirection);
 vec3 linear=plantIllumination(plantLinear(clamp(base,vec3(0.0),vec3(1.0))),n,view,light,roughness,transmission,occlusion,sunVisibility(n,light));
 // Add the phone after sunlight shadowing and before the display transform.
 if(lampRow(0).w>0.0){
  vec3 p=vec3(lampClip.xy*lampRow(0).xy,lampClip.z-lampRow(1).z);
  float face=abs(dot(n,view));
  if(materialKind>=8.0 && materialKind<=9.0)face=0.55+0.45*face;
  linear+=plantLinear(clamp(base,vec3(0.0),vec3(1.0)))*lampBeam(p,0.28+0.72*face)*occlusion;
 }
 vec3 result=plantDisplay(linear);
 float haze=min(0.97,1.0-exp(-length(worldPosition)/max(atmosphere.w,1.0)));
 pixel=vec4(mix(result,atmosphere.rgb,haze),1.0);
}
// END GENERATED PLANT LIGHTING
'''

LIGHT_WGSL = '''// BEGIN GENERATED PLANT LIGHTING
fn plantLinear(c:vec3<f32>)->vec3<f32>{return pow(max(c,vec3<f32>(0.0)),vec3<f32>(2.2));}
fn plantDisplay(c0:vec3<f32>)->vec3<f32>{
 let c=max(c0,vec3<f32>(0.0));let shoulder=vec3<f32>(1.0)-0.2*exp(-(c-vec3<f32>(0.8))/0.2);
 return pow(select(c,shoulder,c>=vec3<f32>(0.8)),vec3<f32>(1.0/2.2));
}
fn barkProfile(uv:vec2<f32>,frequency:f32)->vec3<f32>{
 let w0=uv.y*2.3+uv.x*7.0;let w1=uv.y*6.1-uv.x*39.0;
 let phase=6.2831853*(uv.x*frequency+0.14*sin(w0)+0.055*sin(w1));
 let ridge=0.5+0.5*cos(phase);let dh=-6.2831853*sin(phase)*ridge;
 return vec3<f32>(ridge*ridge,dh*(frequency+0.98*cos(w0)-0.715*cos(w1)),dh*(0.322*cos(w0)+0.3355*cos(w1)));
}
fn dryLeafProfile(uv:vec2<f32>)->vec3<f32>{
 let x=uv.x-0.5;let y=uv.y;let mid=exp(-x*x*900.0);
 let phase=6.2831853*(y*8.0-abs(x)*4.0);let wave=0.5+0.5*cos(phase);
 let wave2=wave*wave;let vein=wave2*wave2;let derivative=-2.0*wave2*wave*sin(phase);
 let envelope=1.0-y*0.7;
 return vec3<f32>(mid*0.00045+vein*envelope*0.00012,
  -0.81*x*mid+derivative*(-25.1327412*sign(x))*envelope*0.00012,
  derivative*50.2654824*envelope*0.00012-vein*0.000084);
}
fn plantIllumination(albedo:vec3<f32>,n:vec3<f32>,view:vec3<f32>,light:vec3<f32>,roughness:f32,transmission:f32,occlusion:f32,visibility:f32)->vec3<f32>{
 let nl=max(dot(n,light),0.0);let nv=max(dot(n,view),0.025);
 let hv=light+view;var h=n;if dot(hv,hv)>0.000001{h=normalize(hv);}
 let nh=max(dot(n,h),0.0);let vh=max(dot(view,h),0.0);
 let rough=clamp(roughness,0.38,0.98);let a=rough*rough;let a2=a*a;
 let denominator=nh*nh*(a2-1.0)+1.0;
 let D=a2/max(3.14159265*denominator*denominator,0.0001);
 let k=(rough+1.0)*(rough+1.0)*0.125;
 let G=(nl/(nl*(1.0-k)+k))*(nv/(nv*(1.0-k)+k));
 let F=vec3<f32>(0.035)+vec3<f32>(0.965)*pow(1.0-vh,5.0);
 let specular=F*(D*G/max(4.0*nl*nv,0.001));
 var through=max(dot(-n,light),0.0)*clamp(transmission,0.0,0.8);
 through*=0.55+0.45*pow(max(dot(-view,light),0.0),3.0);
 let direct=albedo*(vec3<f32>(1.0)-F)*nl+specular*nl+albedo*vec3<f32>(1.0,0.96,0.80)*through;
 let worldUp=normalize(vec3<f32>(scene.sunDirection.w,scene.sunColor.w,scene.ambientColor.w));
 let hemisphere=dot(n,worldUp)*0.5+0.5;
 let sky=mix(vec3<f32>(0.42,0.39,0.30),vec3<f32>(0.80,0.92,1.12),hemisphere);
 let ao=pow(clamp(occlusion,0.02,1.0),1.55);
 let ambient=albedo*pow(max(scene.ambientColor.xyz,vec3<f32>(0.0)),vec3<f32>(1.4))*1.25*sky*ao;
 return ambient+direct*plantLinear(scene.sunColor.xyz)*1.6*visibility;
}
@fragment fn fs_main(i:Output,@builtin(front_facing) front:bool)->@location(0) vec4<f32>{
 let dx=dpdx(i.worldPosition);let dy=dpdy(i.worldPosition);let ux=dpdx(i.uv);let uy=dpdy(i.uv);let footprint=max(length(ux),length(uy));
 var tuft=vec2<f32>(1.0);var coverage:f32;
 if i.materialKind==9.0{tuft=plantTuft(i.uv,i.ridges);coverage=tuft.x;}
 else{coverage=plantCoverage(i.uv,i.materialKind,select(i.ridges,i.properties.z,i.materialKind>1.5&&i.materialKind<4.5),i.properties.y);}
 if coverage<0.0{discard;}
 var n=normalize(i.normal);var base=i.color;var roughness=i.properties.z;var transmission=i.properties.y;
 if i.materialKind==9.0{base*=mix(vec3<f32>(0.88,0.94,0.80),vec3<f32>(1.05,1.02,0.91),tuft.y);}
 if i.materialKind<0.5{
  let ridge=barkProfile(i.uv,i.ridges-floor(i.ridges/1000.0)*1000.0);let det=ux.x*uy.y-ux.y*uy.x;
  if abs(det)>0.0000000001{
   let tangent=(dx*uy.y-dy*ux.y)/det;let bitangent=(-dx*uy.x+dy*ux.x)/det;
   let slope=clamp(ridge.yz*0.0025/vec2<f32>(max(length(tangent),0.025),max(length(bitangent),0.025)),vec2<f32>(-0.60),vec2<f32>(0.60));
   n=normalize(n-normalize(tangent)*slope.x-normalize(bitangent)*slope.y);
  }
  let tile=clamp(i32(floor(i.ridges/1000.0)),8,12);
  let mottling=clamp(woodlandSample(tile,i.uv,footprint)/max(woodlandAverage(tile),vec3<f32>(0.01)),vec3<f32>(0.70),vec3<f32>(1.35));
  base=base*mottling*(0.76+0.34*ridge.x);roughness=clamp(roughness+(ridge.x-0.5)*0.08,0.74,0.98);
 }
 if i.materialKind>0.5&&!(i.materialKind>5.5&&i.materialKind<6.5)&&!front{n=-n;}
 if i.materialKind>5.5&&i.materialKind<6.5{
  let surface=treeSurface(i.uv,i.ridges,i.properties.y,treeLod(ux,uy));if surface.a<0.1{discard;}
  let det=ux.x*uy.y-ux.y*uy.x;
  if abs(det)>0.0000000001{
   let right=normalize((dx*uy.y-dy*ux.y)/det);let up=normalize((-dx*uy.x+dy*ux.x)/det);
   let local=surface.rgb*2.0-vec3<f32>(1.0);n=normalize(right*local.x+up*local.y+n*local.z);
  }
  if surface.a>0.75{base=treeWood(i.ridges);transmission=0.0;}else{transmission=0.42;}
 }
 if i.materialKind>0.5&&i.materialKind<5.5{
  let tile=i32(round(i.materialKind))-1;let tex=vegetationSurface(tile,i.uv,footprint);
  let modulation=clamp(tex.rgb/max(vegetationSurfaceMean(tile).rgb,vec3<f32>(0.01)),vec3<f32>(0.55),vec3<f32>(1.45));
  base*=modulation;roughness=clamp(mix(roughness,tex.a,0.30)-0.12,0.38,0.80);
 }
 if i.materialKind==7.0{let tex=vegetationSurface(i32(round(i.ridges)),i.uv,footprint);base=tex.rgb;roughness=tex.a;}
 if i.materialKind>1.5&&i.materialKind<2.5{roughness=0.56;transmission=0.42;}
 if i.materialKind>2.5&&i.materialKind<4.5{roughness=0.60;}
 if i.materialKind==10.0{
  let detail=1.0-smoothstep(0.015,0.07,footprint);
  let relief=dryLeafProfile(i.uv);let det=ux.x*uy.y-ux.y*uy.x;
  if abs(det)>0.0000000001{
   let tangent=(dx*uy.y-dy*ux.y)/det;let bitangent=(-dx*uy.x+dy*ux.x)/det;
   let slope=clamp(relief.yz*detail/vec2<f32>(max(length(tangent),0.025),max(length(bitangent),0.025)),vec2<f32>(-0.32),vec2<f32>(0.32));
   n=normalize(n-normalize(tangent)*slope.x-normalize(bitangent)*slope.y);
  }
  let blotch=sin(i.uv.x*19.0+sin(i.uv.y*23.0))*sin(i.uv.y*31.0+i.uv.x*9.0);
  let weathering=sin(i.uv.x*47.0-i.uv.y*39.0)*sin(i.uv.y*51.0);
  base*=1.0+detail*(0.13*blotch+0.045*weathering-0.035);
  base=mix(base,base*vec3<f32>(0.87,0.92,1.02),detail*max(blotch,0.0)*0.3);
  roughness=clamp(roughness+detail*blotch*0.05,0.78,0.98);
 }
 // Rounded blade-bundle response for thin grass geometry; roots retain AO.
 var occlusion=i.properties.w;
 if i.materialKind>=8.0&&i.materialKind<=9.0{
  let up=normalize(vec3<f32>(scene.sunDirection.w,scene.sunColor.w,scene.ambientColor.w));
  n=normalize(n+up*0.65);occlusion=0.55+0.45*clamp(occlusion,0.0,1.0);
 }
 let light=normalize(scene.sunDirection.xyz);let view=normalize(-i.worldPosition);
 let linear=plantIllumination(plantLinear(clamp(base,vec3<f32>(0.0),vec3<f32>(1.0))),n,view,light,roughness,transmission,occlusion,visibility(i.shadowPosition,n,light));
 // Sun shadowing must never suppress the independent phone source.
 var lit=linear;
 if lampRow(0u).w>0.0 {
  let p=vec3<f32>(i.lampClip.xy*lampRow(0u).xy,i.lampClip.z-lampRow(1u).z);
  var face=abs(dot(n,view));
  if i.materialKind>=8.0 && i.materialKind<=9.0 {face=0.55+0.45*face;}
  lit+=plantLinear(clamp(base,vec3<f32>(0.0),vec3<f32>(1.0)))*lampBeam(p,0.28+0.72*face)*occlusion;
 }
 let result=plantDisplay(lit);let haze=min(0.97,1.0-exp(-length(i.worldPosition)/max(scene.atmosphere.w,1.0)));
 return vec4<f32>(mix(result,scene.atmosphere.rgb,haze),1.0);
}
@fragment fn fs_shadow(i:ShadowOutput){
 let ux=dpdx(i.uv);let uy=dpdy(i.uv);
 if i.materialKind>5.5&&i.materialKind<6.5{if treeSurface(i.uv,i.ridges,i.mask.x,treeLod(ux,uy)).a<0.1{discard;}return;}
 if plantCoverage(i.uv,i.materialKind,select(i.ridges,i.mask.y,i.materialKind>1.5&&i.materialKind<4.5),i.mask.x)<0.0{discard;}
}
// END GENERATED PLANT LIGHTING
'''

LAYER_GLSL = r'''// BEGIN GENERATED TREE FILTER
const int treeWidths[9]=int[9](192,96,48,24,12,6,3,1,1);
const int treeHeights[9]=int[9](256,128,64,32,16,8,4,2,1);
const int treeOffsets[9]=int[9](0,12582912,15335424,16023552,16195584,16238592,16249344,16252032,16252480);
float treeLod(vec2 ux,vec2 uy){return clamp(log2(max(max(length(ux*vec2(192.0,256.0)),length(uy*vec2(192.0,256.0))),1.0)),0.0,8.0);}
vec4 treeLayerView(vec2 uv,int index,int layer,int level){
 ivec2 size=ivec2(treeWidths[level],treeHeights[level]);
 int start=treeOffsets[level]+((layer*7+index/16)*size.y)*(16*size.x)+(index%16)*size.x;
 vec2 p=clamp(uv,vec2(0.0),vec2(1.0))*vec2(size)-0.5;ivec2 i=ivec2(floor(p));vec2 f=fract(p);
 ivec2 a=clamp(i,ivec2(0),size-1),b=clamp(i+ivec2(1),ivec2(0),size-1);int stride=16*size.x;
 return mix(mix(treeFetchIndex(start+a.y*stride+a.x),treeFetchIndex(start+a.y*stride+b.x),f.x),mix(treeFetchIndex(start+b.y*stride+a.x),treeFetchIndex(start+b.y*stride+b.x),f.x),f.y);
}
vec4 treeLayerLevel(vec2 uv,float tile,int layer,int level){
 int first=clamp(int(floor(tile)),0,111),next=(first/16)*16+(first+1)%16;
 vec4 value=treeLayerView(uv,first,layer,level);float angle=fract(tile);
 if(angle>0.0001)value=mix(value,treeLayerView(uv,next,layer,level),angle);
 return value;
}
vec4 treeLayer(vec2 uv,float tile,int layer,float lod){
 int lower=int(floor(lod)),upper=min(lower+1,8);float fraction=fract(lod);
 vec4 value=treeLayerLevel(uv,tile,layer,lower);
 if(fraction>0.0001)value=mix(value,treeLayerLevel(uv,tile,layer,upper),fraction);
 return value;
}
float treeCutoffView(int index,int layer,int level,float cover){
 if(layer==0)return treeFetchIndex(16271088+level*112+index).r;
 float bin=clamp(cover,0.0,1.0)*16.0;int lower=int(floor(bin)),upper=min(lower+1,16);
 int base=16253952+(level*112+index)*17;
 return mix(treeFetchIndex(base+lower).r,treeFetchIndex(base+upper).r,fract(bin));
}
float treeCutoffLevel(float tile,int layer,int level,float cover){
 int first=clamp(int(floor(tile)),0,111),next=(first/16)*16+(first+1)%16;
 float value=treeCutoffView(first,layer,level,cover),angle=fract(tile);
 if(angle>0.0001)value=mix(value,treeCutoffView(next,layer,level,cover),angle);
 return value;
}
float treeCutoff(float tile,int layer,float lod,float cover){
 int lower=int(floor(lod)),upper=min(lower+1,8);float fraction=fract(lod);
 float value=treeCutoffLevel(tile,layer,lower,cover);
 if(fraction>0.0001)value=mix(value,treeCutoffLevel(tile,layer,upper,cover),fraction);
 return value;
}
vec4 treeSurface(vec2 uv,float tile,float cover,float lod){
 if(cover>0.0){
  vec4 leaf=treeLayer(uv,tile,1,lod);bool accepted=false;
  if(lod<0.001){
   vec2 cell=floor(uv*vec2(192.0,256.0));float seed=fract(sin(dot(cell,vec2(127.1,311.7)))*43758.5453);
   accepted=leaf.a>0.35&&seed<cover;
  }else accepted=leaf.a>treeCutoff(tile,1,lod,cover);
  if(accepted)return vec4(leaf.rgb/max(leaf.a,0.001),0.5);
 }
 vec4 wood=treeLayer(uv,tile,0,lod);float cutoff=lod<0.001?0.35:treeCutoff(tile,0,lod,1.0);
 if(wood.a>cutoff)return vec4(wood.rgb/max(wood.a,0.001),1.0);
 return vec4(0.0);
}
// END GENERATED TREE FILTER
'''
LAYER_WGSL = r'''// BEGIN GENERATED TREE FILTER
const treeWidths=array<i32,9>(192,96,48,24,12,6,3,1,1);
const treeHeights=array<i32,9>(256,128,64,32,16,8,4,2,1);
const treeOffsets=array<i32,9>(0,12582912,15335424,16023552,16195584,16238592,16249344,16252032,16252480);
fn treeLod(ux:vec2<f32>,uy:vec2<f32>)->f32{return clamp(log2(max(max(length(ux*vec2<f32>(192.0,256.0)),length(uy*vec2<f32>(192.0,256.0))),1.0)),0.0,8.0);}
fn treeLayerView(uv:vec2<f32>,index:i32,layer:i32,level:i32)->vec4<f32>{
 let size=vec2<i32>(treeWidths[level],treeHeights[level]);
 let start=treeOffsets[level]+((layer*7+index/16)*size.y)*(16*size.x)+(index%16)*size.x;
 let p=clamp(uv,vec2<f32>(0.0),vec2<f32>(1.0))*vec2<f32>(size)-vec2<f32>(0.5);let i=vec2<i32>(floor(p));let f=fract(p);
 let a=clamp(i,vec2<i32>(0),size-vec2<i32>(1));let b=clamp(i+vec2<i32>(1),vec2<i32>(0),size-vec2<i32>(1));let stride=16*size.x;
 return mix(mix(treeFetchIndex(start+a.y*stride+a.x),treeFetchIndex(start+a.y*stride+b.x),f.x),mix(treeFetchIndex(start+b.y*stride+a.x),treeFetchIndex(start+b.y*stride+b.x),f.x),f.y);
}
fn treeLayerLevel(uv:vec2<f32>,tile:f32,layer:i32,level:i32)->vec4<f32>{
 let first=clamp(i32(floor(tile)),0,111);let next=(first/16)*16+(first+1)%16;
 var value=treeLayerView(uv,first,layer,level);let angle=fract(tile);
 if angle>0.0001{value=mix(value,treeLayerView(uv,next,layer,level),angle);}
 return value;
}
fn treeLayer(uv:vec2<f32>,tile:f32,layer:i32,lod:f32)->vec4<f32>{
 let lower=i32(floor(lod));let upper=min(lower+1,8);let fraction=fract(lod);
 var value=treeLayerLevel(uv,tile,layer,lower);
 if fraction>0.0001{value=mix(value,treeLayerLevel(uv,tile,layer,upper),fraction);}
 return value;
}
fn treeCutoffView(index:i32,layer:i32,level:i32,cover:f32)->f32{
 if layer==0{return treeFetchIndex(16271088+level*112+index).r;}
 let bin=clamp(cover,0.0,1.0)*16.0;let lower=i32(floor(bin));let upper=min(lower+1,16);
 let base=16253952+(level*112+index)*17;
 return mix(treeFetchIndex(base+lower).r,treeFetchIndex(base+upper).r,fract(bin));
}
fn treeCutoffLevel(tile:f32,layer:i32,level:i32,cover:f32)->f32{
 let first=clamp(i32(floor(tile)),0,111);let next=(first/16)*16+(first+1)%16;
 var value=treeCutoffView(first,layer,level,cover);let angle=fract(tile);
 if angle>0.0001{value=mix(value,treeCutoffView(next,layer,level,cover),angle);}
 return value;
}
fn treeCutoff(tile:f32,layer:i32,lod:f32,cover:f32)->f32{
 let lower=i32(floor(lod));let upper=min(lower+1,8);let fraction=fract(lod);
 var value=treeCutoffLevel(tile,layer,lower,cover);
 if fraction>0.0001{value=mix(value,treeCutoffLevel(tile,layer,upper,cover),fraction);}
 return value;
}
fn treeSurface(uv:vec2<f32>,tile:f32,cover:f32,lod:f32)->vec4<f32>{
 if cover>0.0{
  let leaf=treeLayer(uv,tile,1,lod);var accepted=false;
  if lod<0.001{
   let cell=floor(uv*vec2<f32>(192.0,256.0));let seed=fract(sin(dot(cell,vec2<f32>(127.1,311.7)))*43758.5453);
   accepted=leaf.a>0.35&&seed<cover;
  }else{accepted=leaf.a>treeCutoff(tile,1,lod,cover);}
  if accepted{return vec4<f32>(leaf.rgb/max(leaf.a,0.001),0.5);}
 }
 let wood=treeLayer(uv,tile,0,lod);var cutoff=0.35;if lod>=0.001{cutoff=treeCutoff(tile,0,lod,1.0);}
 if wood.a>cutoff{return vec4<f32>(wood.rgb/max(wood.a,0.001),1.0);}
 return vec4<f32>(0.0);
}
// END GENERATED TREE FILTER
'''

def tree_filter(source,wgsl,storage=False):
    if '// BEGIN GENERATED TREE FILTER' in source:
        start=source.index(('fn ' if wgsl else 'vec4 ')+'treeFetchIndex(')
    else:
        start=source.index(('fn ' if wgsl else 'vec4 ')+'treeLayerView(')
    end=source.index(('fn ' if wgsl else 'vec3 ')+'treeWood(',start)
    if wgsl:
        fetch='fn treeFetchIndex(index:i32)->vec4<f32>{return unpack4x8unorm(treeImpostors.pixels[u32(index)]);}'
    elif storage:
        fetch='vec4 treeFetchIndex(int index){return unpackUnorm4x8(treeImpostors.pixels[index]);}'
    else:
        fetch='vec4 treeFetchIndex(int index){return texelFetch(treeAtlas,ivec2(index%3072,index/3072),0);}'
    # The generated block includes fetch so a second run has exactly one copy.
    return source[:start]+fetch+'\n'+(LAYER_WGSL if wgsl else LAYER_GLSL)+source[end:]

def replace_block(source,start,end,text):
    a=source.index(start);b=source.index(end,a)
    return source[:a]+text+source[b:]

for vertex_name in ['vegetation.vert','vegetation.gl.vert','vegetation.ios.vert']:
    vertex_path=ROOT/vertex_name;vertex_source=vertex_path.read_text()
    vertex_source=vertex_source.replace('vec4 ambientColor_;uvec4 options;', 'vec4 ambientColor_;vec4 atmosphere_;uvec4 options;')
    if vertex_name=='vegetation.vert':
        vertex_source=vertex_source.replace('flat layout(location=4) out vec4 material;', 'layout(location=4) out vec4 material;')
        if 'out float materialKind;' not in vertex_source:
            vertex_source=vertex_source.replace('layout(location=6) out vec4 shadowPosition;', 'layout(location=6) out vec4 shadowPosition;\nflat layout(location=7) out float materialKind;')
    else:
        vertex_source=vertex_source.replace('flat out vec4 material;', 'out vec4 material;')
        if 'out float materialKind;' not in vertex_source:
            vertex_source=vertex_source.replace('out vec4 shadowPosition;', 'out vec4 shadowPosition;\nflat out float materialKind;')
    if 'materialKind=properties.x;' not in vertex_source:
        vertex_source=vertex_source.replace('material=properties;', 'material=properties;materialKind=properties.x;')
    vertex_path.write_text(vertex_source)

for name in ['vegetation.wgsl','vegetation.frag','vegetation.gl.frag','vegetation.ios.frag']:
    path=ROOT/name;s=path.read_text();wg=name.endswith('.wgsl')
    if wg:
        s=s.replace('@location(4) @interpolate(flat) properties:vec4<f32>', '@location(4) properties:vec4<f32>')
        if '@location(7) @interpolate(flat) materialKind:f32' not in s:
            s=s.replace('@location(6) shadowPosition:vec4<f32>};', '@location(6) shadowPosition:vec4<f32>,@location(7) @interpolate(flat) materialKind:f32};')
        if 'o.materialKind=i.properties.x;' not in s:
            s=s.replace('o.properties=i.properties;', 'o.properties=i.properties;o.materialKind=i.properties.x;')
    elif name=='vegetation.frag':
        s=s.replace('flat layout(location=4) in vec4 material;', 'layout(location=4) in vec4 material;')
        if 'in float materialKind;' not in s:
            s=s.replace('layout(location=6) in vec4 shadowPosition;', 'layout(location=6) in vec4 shadowPosition;\nflat layout(location=7) in float materialKind;')
    else:
        s=s.replace('flat in vec4 material;', 'in vec4 material;')
        if 'in float materialKind;' not in s:
            s=s.replace('in vec4 shadowPosition;', 'in vec4 shadowPosition;\nflat in float materialKind;')
    if wg:
        s=s.replace('ambientColor:vec4<f32>,options:', 'ambientColor:vec4<f32>,atmosphere:vec4<f32>,options:')
    elif name=='vegetation.frag':
        s=s.replace('vec4 ambientColor_;uvec4 options;', 'vec4 ambientColor_;vec4 atmosphere_;uvec4 options;')
        if '#define atmosphere' not in s:
            s=s.replace('#define shadowsEnabled', '#define atmosphere scene.atmosphere_\n#define worldUp vec3(scene.sunDirection_.w,scene.sunColor_.w,scene.ambientColor_.w)\n#define shadowsEnabled')
    elif 'uniform vec3 worldUp;' not in s:
        s=s.replace('uniform sampler2D shadowDepth;', 'uniform vec3 worldUp;uniform vec4 atmosphere;\nuniform sampler2D shadowDepth;')
    s=tree_filter(s,wg,name=='vegetation.frag')
    mask_start='// BEGIN GENERATED PLANT COVERAGE' if '// BEGIN GENERATED PLANT COVERAGE' in s else ('fn ' if wg else 'float ')+'paFoliage('
    s=replace_block(s,mask_start,'fn visibility(' if wg else 'float sunVisibility(',MASK_WGSL if wg else MASK_GLSL)
    main_start='// BEGIN GENERATED PLANT LIGHTING' if '// BEGIN GENERATED PLANT LIGHTING' in s else ('@fragment fn fs_main' if wg else 'void main()')
    s=s[:s.index(main_start)]+(LIGHT_WGSL if wg else LIGHT_GLSL)
    path.write_text(s)

for name in ['vegetation.shadow.frag','vegetation.shadow.ios.frag','vegetation.shadow.vk.frag']:
    path=ROOT/name;s=path.read_text()
    if name=='vegetation.shadow.vk.frag':
        s=s.replace('layout(location=4) flat in vec4 material;', 'layout(location=4) in vec4 material;')
        if 'in float materialKind;' not in s:
            s=s.replace('layout(location=2) in vec2 leafUV;', 'layout(location=2) in vec2 leafUV;layout(location=7) flat in float materialKind;')
    else:
        s=s.replace('flat in vec4 material;', 'in vec4 material;')
        if 'in float materialKind;' not in s:
            s=s.replace('in vec2 leafUV;', 'in vec2 leafUV;flat in float materialKind;')
    s=tree_filter(s,False,name=='vegetation.shadow.vk.frag')
    mask_start='// BEGIN GENERATED PLANT COVERAGE' if '// BEGIN GENERATED PLANT COVERAGE' in s else 'float paFoliage('
    s=s[:s.index(mask_start)]+MASK_GLSL+'''void main(){
 vec2 ux=dFdx(leafUV),uy=dFdy(leafUV);
 if(materialKind>5.5&&materialKind<6.5){if(treeSurface(leafUV,barkRidges,material.y,treeLod(ux,uy)).a<0.1)discard;return;}
 if(plantCoverage(leafUV,materialKind,(materialKind>1.5&&materialKind<4.5)?material.z:barkRidges,material.y)<0.0)discard;
}
'''
    path.write_text(s)
print('Generated shared vegetation illumination, silhouettes and continuous atlas views.')
