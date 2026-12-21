#version 450
layout(location=0) in vec3 worldPosition;layout(location=1) in vec3 surfaceNormal;layout(location=2) in vec2 leafUV;layout(location=3) in vec3 baseColor;
layout(location=4) in vec4 material;flat layout(location=5) in float barkRidges;layout(location=6) in vec4 shadowPosition;
flat layout(location=7) in float materialKind;
layout(set=0,binding=0,std140) uniform Scene {mat4 viewProjection;mat4 sunViewProjection;vec4 sunDirection_;vec4 sunColor_;vec4 ambientColor_;vec4 atmosphere_;uvec4 options;} scene;
#define viewProjection scene.viewProjection
#define sunViewProjection scene.sunViewProjection
#define sunDirection scene.sunDirection_.xyz
#define sunColor scene.sunColor_.xyz
#define ambientColor scene.ambientColor_.xyz
#define atmosphere scene.atmosphere_
#define worldUp vec3(scene.sunDirection_.w,scene.sunColor_.w,scene.ambientColor_.w)
#define shadowsEnabled (scene.options.x!=0u)
layout(set=0,binding=1) uniform sampler2D shadowDepth;
layout(location=0) out vec4 pixel;


// BEGIN TREE IMPOSTORS: baked from actual detailed branch/foliage meshes.
layout(set=0,binding=3,std430) readonly buffer TreeImpostors {uint pixels[];} treeImpostors;
vec4 treeFetch(ivec2 p){
 p=clamp(p,ivec2(0),ivec2(3071,3583));
 return unpackUnorm4x8(treeImpostors.pixels[p.y*3072+p.x]);
}
vec4 treeFetchIndex(int index){return unpackUnorm4x8(treeImpostors.pixels[index]);}
// BEGIN GENERATED TREE FILTER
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
vec3 treeWood(float tile){int species=clamp(int(tile)/16,0,6);if(species==0)return vec3(0.36,0.32,0.27);if(species==1)return vec3(0.34,0.32,0.30);if(species==2)return vec3(0.30,0.25,0.21);if(species==4)return vec3(0.34,0.31,0.27);if(species==5)return vec3(0.22,0.18,0.16);if(species==6)return vec3(0.48,0.39,0.24);return vec3(0.30,0.23,0.19);}
// END TREE IMPOSTORS
// BEGIN AUTHORED VEGETATION IMAGE SURFACES
vec4 vegetationSurfaceTexel(int tile,ivec2 point){
 ivec2 p=(point%ivec2(256)+ivec2(256))%ivec2(256);int t=clamp(tile,0,23);
 ivec2 xy=ivec2((t%12)*256+p.x,3584+(t/12)*256+p.y);
 return unpackUnorm4x8(treeImpostors.pixels[xy.y*3072+xy.x]);
}
vec4 vegetationSurfaceMean(int tile){
 if(tile==0)return vec4(0.49385374,0.50852266,0.45473661,0.82000000);
 if(tile==1)return vec4(0.49385374,0.50852266,0.45473661,0.82000000);
 if(tile==2)return vec4(0.49385374,0.50852266,0.45473661,0.82000000);
 if(tile==3)return vec4(0.49385374,0.50852266,0.45473661,0.82000000);
 if(tile==4)return vec4(0.49385374,0.50852266,0.45473661,0.82000000);
 if(tile==5)return vec4(0.11904224,0.26779824,0.04432729,0.65093833);
 if(tile==6)return vec4(0.22799999,0.37049999,0.07125000,0.40000001);
 if(tile==7)return vec4(0.18854897,0.31742385,0.05477771,0.65093833);
 if(tile==8)return vec4(0.03525339,0.11904224,0.05477771,0.38101193);
 if(tile==9)return vec4(0.16834198,0.10400350,0.05445212,0.65014106);
 if(tile==10)return vec4(0.88350001,0.63650002,0.67449998,0.40000001);
 if(tile==11)return vec4(0.39899999,0.04275000,0.09500000,0.40000001);
 if(tile==12)return vec4(0.15872180,0.30750230,0.06438728,0.65093833);
 if(tile==13)return vec4(0.11400000,0.07125000,0.03325000,0.40000001);
 if(tile==14)return vec4(0.36154088,0.31128383,0.25099161,0.93486679);
 if(tile==15)return vec4(0.23097585,0.25098419,0.28111485,0.93486845);
 if(tile==16)return vec4(0.48255691,0.46251589,0.39222664,0.93527102);
 return vec4(0.5,0.5,0.5,0.8);}
vec4 vegetationSurface(int tile,vec2 uv,float footprint){
 vec2 p=fract(uv)*256.0-vec2(0.5);ivec2 i=ivec2(floor(p));vec2 f=fract(p);
 vec4 color=mix(mix(vegetationSurfaceTexel(tile,i),vegetationSurfaceTexel(tile,i+ivec2(1,0)),f.x),mix(vegetationSurfaceTexel(tile,i+ivec2(0,1)),vegetationSurfaceTexel(tile,i+ivec2(1,1)),f.x),f.y);
 return mix(color,vegetationSurfaceMean(tile),smoothstep(1.0,8.0,footprint*256.0));
}
// END AUTHORED VEGETATION IMAGE SURFACES
// BEGIN GENERATED PLANT COVERAGE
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
float sunVisibility(vec3 n,vec3 light){
 if(!shadowsEnabled)return 1.0;
 vec3 q=shadowPosition.xyz/shadowPosition.w;q.xy=q.xy*0.5+0.5;q.y=1.0-q.y;
 if(any(lessThan(q,vec3(0.0)))||any(greaterThan(q,vec3(1.0))))return 1.0;
 vec2 texel=1.0/vec2(textureSize(shadowDepth,0));
 float bias=max(0.00015,0.0006*(1.0-abs(dot(n,light))));float sum=0.0;
 for(int x=-1;x<=1;x++)for(int y=-1;y<=1;y++)sum+=q.z-bias<=texture(shadowDepth,q.xy+vec2(x,y)*texel).r?1.0:0.0;
 return sum/9.0;
}
// BEGIN GENERATED WOODLAND MATERIALS
layout(set=0,binding=2,std430) readonly buffer WoodlandStorage {uint width;uint height;uint pixels[];} woodlandStorage;
vec4 woodlandFetch(int tile,ivec2 p){p=ivec2((p.x%24+24)%24,(p.y%24+24)%24);return unpackUnorm4x8(woodlandStorage.pixels[4194306u+uint((p.y+tile*24)*24+p.x)]);}
vec3 woodlandAverage(int tile){
 if(tile==0)return vec3(0.39563589,0.60928649,0.30095316);
 if(tile==1)return vec3(0.19842048,0.26574755,0.18027642);
 if(tile==2)return vec3(0.19780773,0.26401825,0.17907816);
 if(tile==3)return vec3(0.33482435,0.23693491,0.14880174);
 if(tile==4)return vec3(0.09831836,0.15777505,0.26610839);
 if(tile==5)return vec3(0.28362609,0.20529684,0.12704248);
 if(tile==6)return vec3(0.74554058,0.68303377,0.49137391);
 if(tile==7)return vec3(0.66249319,0.57255583,0.43877996);
 if(tile==8)return vec3(0.46759940,0.42123502,0.37997685);
 if(tile==9)return vec3(0.49703159,0.43745915,0.38775191);
 if(tile==10)return vec3(0.32685185,0.27126225,0.22078568);
 if(tile==11)return vec3(0.39304194,0.34652097,0.27423747);
 if(tile==12)return vec3(0.38204657,0.30001362,0.25578704);
 if(tile==13)return vec3(0.19680011,0.25918437,0.17717865);
 if(tile==14)return vec3(0.19862473,0.26670071,0.18103894);
 if(tile==15)return vec3(0.19155093,0.14415850,0.23408224);
 if(tile==16)return vec3(0.11437908,0.33587282,0.56011029);
 if(tile==17)return vec3(0.26125408,0.28304058,0.31373230);
 if(tile==18)return vec3(0.25842184,0.28007217,0.31021923);
 if(tile==19)return vec3(0.29573121,0.32034995,0.35297522);
 if(tile==20)return vec3(0.26116558,0.28299973,0.31272467);
 if(tile==21)return vec3(0.25797249,0.28061683,0.31349401);
 if(tile==22)return vec3(0.26966231,0.29324619,0.32607571);
 if(tile==23)return vec3(0.26966912,0.29235430,0.32373366);
 if(tile==24)return vec3(0.02896242,0.01410675,0.03665577);
 if(tile==25)return vec3(0.03061683,0.06396378,0.07830882);
 if(tile==26)return vec3(0.01889978,0.03585920,0.04215686);
 if(tile==27)return vec3(0.03504902,0.01921977,0.04114243);
 if(tile==28)return vec3(0.09874047,0.15833333,0.11574755);
 if(tile==29)return vec3(0.08443627,0.10982435,0.15168845);
 if(tile==30)return vec3(0.07925517,0.09769199,0.14017565);
 if(tile==31)return vec3(0.09990468,0.10285267,0.15567130);
 if(tile==32)return vec3(0.07241966,0.07071078,0.11083197);
 if(tile==33)return vec3(0.16548203,0.31998230,0.17498638);
 if(tile==34)return vec3(0.16644880,0.32109205,0.17574891);
 if(tile==35)return vec3(0.16569308,0.31986656,0.17501362);
 if(tile==36)return vec3(0.16309913,0.31642157,0.17270561);
 if(tile==37)return vec3(0.96225490,0.52310730,0.14091095);
 if(tile==38)return vec3(0.97115332,0.56880447,0.17783905);
 if(tile==39)return vec3(0.98772467,0.65448666,0.23805147);
 if(tile==40)return vec3(0.94377723,0.45564406,0.10972903);
 if(tile==41)return vec3(0.97953431,0.61130174,0.20058551);
 if(tile==42)return vec3(0.97046569,0.56032135,0.16506672);
 if(tile==43)return vec3(0.98204657,0.62770289,0.22244009);
 if(tile==44)return vec3(0.97249455,0.57286901,0.17500681);
 if(tile==45)return vec3(0.95632489,0.50240332,0.13588644);
 if(tile==46)return vec3(0.03848039,0.04840686,0.08996460);
 if(tile==47)return vec3(0.33696215,0.34112881,0.35018382);
return vec3(0.3);}
vec3 woodlandSample(int tile,vec2 uv,float footprint){
 vec2 p=fract(uv)*24.0-0.5;ivec2 i=ivec2(floor(p));vec2 f=fract(p);
 vec3 color=mix(mix(woodlandFetch(tile,i).rgb,woodlandFetch(tile,i+ivec2(1,0)).rgb,f.x),mix(woodlandFetch(tile,i+ivec2(0,1)).rgb,woodlandFetch(tile,i+ivec2(1,1)).rgb,f.x),f.y);
 return mix(color,woodlandAverage(tile),smoothstep(1.0,8.0,footprint*24.0));
}
// END GENERATED WOODLAND MATERIALS
// BEGIN PHONE SPOTLIGHT
layout(location=8) in vec4 lampClip;
vec4 lampRow(int row) {
    int i=4603750+row*4;
    return uintBitsToFloat(uvec4(woodlandStorage.pixels[i],woodlandStorage.pixels[i+1],woodlandStorage.pixels[i+2],woodlandStorage.pixels[i+3]));
}
float lampPlane(int n) { return lampRow(2+n/4)[n%4]; }
float lampOcclusion(int cell,vec3 point,vec2 bias) {
    int n=3*cell;
    vec3 plane=vec3(lampPlane(n),lampPlane(n+1),lampPlane(n+2));
    return smoothstep(bias.x,bias.y,dot(plane,point));
}
vec3 lampBeam(vec3 point,float facing) {
    vec4 info=lampRow(0);
    if(info.w<=0.0 || point.z<=0.0 || point.z>=info.z) return vec3(0.0);
    float d=length(point);
    vec4 cone=lampRow(1);
    float cosine=point.z/d;
    if(d>=info.z || cosine<=cone.x) return vec3(0.0);
    // The bias covers small differences between visible soil and collision
    // geometry. Larger foreground occluders still cast a full shadow.
    vec2 bias=vec2(1.002,1.012)+vec2(0.018,0.085)/d;
    vec2 cell=clamp((point.xy/point.z*cone.x/sqrt(1.0-cone.x*cone.x)+1.0)*8.0,0.0,16.0);
    vec2 start=min(floor(cell),vec2(15.0));
    vec2 t=cell-start;
    int i=int(start.y)*17+int(start.x);
    float shadow=mix(mix(lampOcclusion(i,point,bias),lampOcclusion(i+1,point,bias),t.x),
                     mix(lampOcclusion(i+17,point,bias),lampOcclusion(i+18,point,bias),t.x),t.y);
    float axis=0.5+0.5*cosine;
    float energy=info.w*smoothstep(cone.x,cone.y,cosine)*axis*axis*(1.0-smoothstep(info.z*0.52,info.z,d));
    return vec3(0.917647,0.949020,1.0)*(0.8*energy*clamp(facing,0.0,1.0)*(1.0-shadow));
}
// END PHONE SPOTLIGHT
// BEGIN GENERATED PLANT LIGHTING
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
