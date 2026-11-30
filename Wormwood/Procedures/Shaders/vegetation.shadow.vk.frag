#version 450
// Shadow depth pass uses the same material silhouette as the color pass.
layout(location=2) in vec2 leafUV;layout(location=7) flat in float materialKind;layout(location=4) in vec4 material;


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
layout(location=5) flat in float barkRidges;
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
void main(){
 vec2 ux=dFdx(leafUV),uy=dFdy(leafUV);
 if(materialKind>5.5&&materialKind<6.5){if(treeSurface(leafUV,barkRidges,material.y,treeLod(ux,uy)).a<0.1)discard;return;}
 if(plantCoverage(leafUV,materialKind,(materialKind>1.5&&materialKind<4.5)?material.z:barkRidges,material.y)<0.0)discard;
}
