// 16-float vertex ABI matches vegetation.gl.vert. Canonical projection depth 0..1.
struct Scene {viewProjection:mat4x4<f32>,sunViewProjection:mat4x4<f32>,sunDirection:vec4<f32>,sunColor:vec4<f32>,ambientColor:vec4<f32>,atmosphere:vec4<f32>,options:vec4<u32>};
@group(0) @binding(0) var<uniform> scene:Scene;
@group(0) @binding(1) var shadowDepth:texture_depth_2d;
struct Input {@location(0) position:vec3<f32>,@location(1) normal:vec3<f32>,@location(2) uv:vec2<f32>,@location(3) color:vec3<f32>,@location(4) properties:vec4<f32>,@location(5) ridges:f32};
struct Output {@location(8) lampClip:vec4<f32>,@builtin(position) position:vec4<f32>,@location(0) worldPosition:vec3<f32>,@location(1) normal:vec3<f32>,@location(2) uv:vec2<f32>,@location(3) color:vec3<f32>,@location(4) properties:vec4<f32>,@location(5) @interpolate(flat) ridges:f32,@location(6) shadowPosition:vec4<f32>,@location(7) @interpolate(flat) materialKind:f32};
fn vegetationVertex(i:Input)->Output {var o:Output;o.position=scene.viewProjection*vec4<f32>(i.position,1.0);o.lampClip=vec4<f32>(o.position.xyw,0.0);o.worldPosition=i.position;o.normal=i.normal;o.uv=i.uv;o.color=i.color;o.properties=i.properties;o.materialKind=i.properties.x;o.ridges=i.ridges;o.shadowPosition=scene.sunViewProjection*vec4<f32>(i.position,1.0);return o;}
@vertex fn vs_main(i:Input)->Output {return vegetationVertex(i);}
// Shadow coverage only uses the authored mask. No camera projection,
// lighting, surface normals or lamp coordinates travel through this pass.
struct ShadowOutput {
 @builtin(position) position:vec4<f32>,
 @location(2) uv:vec2<f32>,
 @location(4) mask:vec2<f32>,
 @location(5) @interpolate(flat) ridges:f32,
 @location(7) @interpolate(flat) materialKind:f32
};
@vertex fn vs_shadow(i:Input)->ShadowOutput {
 return ShadowOutput(scene.sunViewProjection*vec4<f32>(i.position,1.0),i.uv,i.properties.yz,i.ridges,i.properties.x);
}
// BEGIN TREE IMPOSTORS
struct TreeImpostors {pixels:array<u32>};
@group(0) @binding(3) var<storage,read> treeImpostors:TreeImpostors;
fn treeFetch(point:vec2<i32>)->vec4<f32>{let p=clamp(point,vec2<i32>(0),vec2<i32>(3071,3583));return unpack4x8unorm(treeImpostors.pixels[u32(p.y*3072+p.x)]);}
fn treeFetchIndex(index:i32)->vec4<f32>{return unpack4x8unorm(treeImpostors.pixels[u32(index)]);}
// BEGIN GENERATED TREE FILTER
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
fn treeWood(tile:f32)->vec3<f32>{let species=clamp(i32(tile)/16,0,6);if species==0{return vec3<f32>(0.36,0.32,0.27);}if species==1{return vec3<f32>(0.34,0.32,0.30);}if species==2{return vec3<f32>(0.30,0.25,0.21);}if species==4{return vec3<f32>(0.34,0.31,0.27);}if species==5{return vec3<f32>(0.22,0.18,0.16);}if species==6{return vec3<f32>(0.48,0.39,0.24);}return vec3<f32>(0.30,0.23,0.19);}
// END TREE IMPOSTORS
// BEGIN AUTHORED VEGETATION IMAGE SURFACES
fn vegetationSurfaceTexel(tile:i32,point:vec2<i32>)->vec4<f32>{
 let p=(point%vec2<i32>(256)+vec2<i32>(256))%vec2<i32>(256);let t=clamp(tile,0,23);
 let xy=vec2<i32>((t%12)*256+p.x,3584+(t/12)*256+p.y);
 return unpack4x8unorm(treeImpostors.pixels[u32(xy.y*3072+xy.x)]);
}
fn vegetationSurfaceMean(tile:i32)->vec4<f32>{
 if tile==0{return vec4<f32>(0.49385374,0.50852266,0.45473661,0.82000000);}
 if tile==1{return vec4<f32>(0.49385374,0.50852266,0.45473661,0.82000000);}
 if tile==2{return vec4<f32>(0.49385374,0.50852266,0.45473661,0.82000000);}
 if tile==3{return vec4<f32>(0.49385374,0.50852266,0.45473661,0.82000000);}
 if tile==4{return vec4<f32>(0.49385374,0.50852266,0.45473661,0.82000000);}
 if tile==5{return vec4<f32>(0.11904224,0.26779824,0.04432729,0.65093833);}
 if tile==6{return vec4<f32>(0.22799999,0.37049999,0.07125000,0.40000001);}
 if tile==7{return vec4<f32>(0.18854897,0.31742385,0.05477771,0.65093833);}
 if tile==8{return vec4<f32>(0.03525339,0.11904224,0.05477771,0.38101193);}
 if tile==9{return vec4<f32>(0.16834198,0.10400350,0.05445212,0.65014106);}
 if tile==10{return vec4<f32>(0.88350001,0.63650002,0.67449998,0.40000001);}
 if tile==11{return vec4<f32>(0.39899999,0.04275000,0.09500000,0.40000001);}
 if tile==12{return vec4<f32>(0.15872180,0.30750230,0.06438728,0.65093833);}
 if tile==13{return vec4<f32>(0.11400000,0.07125000,0.03325000,0.40000001);}
 if tile==14{return vec4<f32>(0.36154088,0.31128383,0.25099161,0.93486679);}
 if tile==15{return vec4<f32>(0.23097585,0.25098419,0.28111485,0.93486845);}
 if tile==16{return vec4<f32>(0.48255691,0.46251589,0.39222664,0.93527102);}
 return vec4<f32>(0.5,0.5,0.5,0.8);}
fn vegetationSurface(tile:i32,uv:vec2<f32>,footprint:f32)->vec4<f32>{
 let p=fract(uv)*256.0-vec2<f32>(0.5);let i=vec2<i32>(floor(p));let f=fract(p);
 let color=mix(mix(vegetationSurfaceTexel(tile,i),vegetationSurfaceTexel(tile,i+vec2<i32>(1,0)),f.x),mix(vegetationSurfaceTexel(tile,i+vec2<i32>(0,1)),vegetationSurfaceTexel(tile,i+vec2<i32>(1,1)),f.x),f.y);
 return mix(color,vegetationSurfaceMean(tile),smoothstep(1.0,8.0,footprint*256.0));
}
// END AUTHORED VEGETATION IMAGE SURFACES
// BEGIN GENERATED PLANT COVERAGE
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
fn visibility(shadowPosition:vec4<f32>,n:vec3<f32>,light:vec3<f32>)->f32 {
 if scene.options.x==0u{return 1.0;}
 var q=shadowPosition.xyz/shadowPosition.w;q=vec3<f32>(q.x*0.5+0.5,0.5-q.y*0.5,q.z);
 if any(q<vec3<f32>(0.0))||any(q>vec3<f32>(1.0)){return 1.0;}
 let size=vec2<i32>(textureDimensions(shadowDepth));let p=vec2<i32>(q.xy*vec2<f32>(size));
 let bias=max(0.00015,0.0006*(1.0-abs(dot(n,light))));var sum=0.0;
 for(var x=-1;x<=1;x++){for(var y=-1;y<=1;y++){let z=textureLoad(shadowDepth,clamp(p+vec2<i32>(x,y),vec2<i32>(0),size-vec2<i32>(1)),0);sum+=select(0.0,1.0,q.z-bias<=z);}}
 return sum/9.0;
}
// BEGIN GENERATED WOODLAND MATERIALS
struct WoodlandStorage {width:u32,height:u32,pixels:array<u32>};
@group(0) @binding(2) var<storage,read> woodlandStorage:WoodlandStorage;
fn woodlandFetch(tile:i32,point:vec2<i32>)->vec4<f32>{let p=(point%vec2<i32>(24)+vec2<i32>(24))%vec2<i32>(24);return unpack4x8unorm(woodlandStorage.pixels[4194306u+u32((p.y+tile*24)*24+p.x)]);}
fn woodlandAverage(tile:i32)->vec3<f32>{
 if tile==0{return vec3<f32>(0.39563589,0.60928649,0.30095316);}
 if tile==1{return vec3<f32>(0.19842048,0.26574755,0.18027642);}
 if tile==2{return vec3<f32>(0.19780773,0.26401825,0.17907816);}
 if tile==3{return vec3<f32>(0.33482435,0.23693491,0.14880174);}
 if tile==4{return vec3<f32>(0.09831836,0.15777505,0.26610839);}
 if tile==5{return vec3<f32>(0.28362609,0.20529684,0.12704248);}
 if tile==6{return vec3<f32>(0.74554058,0.68303377,0.49137391);}
 if tile==7{return vec3<f32>(0.66249319,0.57255583,0.43877996);}
 if tile==8{return vec3<f32>(0.46759940,0.42123502,0.37997685);}
 if tile==9{return vec3<f32>(0.49703159,0.43745915,0.38775191);}
 if tile==10{return vec3<f32>(0.32685185,0.27126225,0.22078568);}
 if tile==11{return vec3<f32>(0.39304194,0.34652097,0.27423747);}
 if tile==12{return vec3<f32>(0.38204657,0.30001362,0.25578704);}
 if tile==13{return vec3<f32>(0.19680011,0.25918437,0.17717865);}
 if tile==14{return vec3<f32>(0.19862473,0.26670071,0.18103894);}
 if tile==15{return vec3<f32>(0.19155093,0.14415850,0.23408224);}
 if tile==16{return vec3<f32>(0.11437908,0.33587282,0.56011029);}
 if tile==17{return vec3<f32>(0.26125408,0.28304058,0.31373230);}
 if tile==18{return vec3<f32>(0.25842184,0.28007217,0.31021923);}
 if tile==19{return vec3<f32>(0.29573121,0.32034995,0.35297522);}
 if tile==20{return vec3<f32>(0.26116558,0.28299973,0.31272467);}
 if tile==21{return vec3<f32>(0.25797249,0.28061683,0.31349401);}
 if tile==22{return vec3<f32>(0.26966231,0.29324619,0.32607571);}
 if tile==23{return vec3<f32>(0.26966912,0.29235430,0.32373366);}
 if tile==24{return vec3<f32>(0.02896242,0.01410675,0.03665577);}
 if tile==25{return vec3<f32>(0.03061683,0.06396378,0.07830882);}
 if tile==26{return vec3<f32>(0.01889978,0.03585920,0.04215686);}
 if tile==27{return vec3<f32>(0.03504902,0.01921977,0.04114243);}
 if tile==28{return vec3<f32>(0.09874047,0.15833333,0.11574755);}
 if tile==29{return vec3<f32>(0.08443627,0.10982435,0.15168845);}
 if tile==30{return vec3<f32>(0.07925517,0.09769199,0.14017565);}
 if tile==31{return vec3<f32>(0.09990468,0.10285267,0.15567130);}
 if tile==32{return vec3<f32>(0.07241966,0.07071078,0.11083197);}
 if tile==33{return vec3<f32>(0.16548203,0.31998230,0.17498638);}
 if tile==34{return vec3<f32>(0.16644880,0.32109205,0.17574891);}
 if tile==35{return vec3<f32>(0.16569308,0.31986656,0.17501362);}
 if tile==36{return vec3<f32>(0.16309913,0.31642157,0.17270561);}
 if tile==37{return vec3<f32>(0.96225490,0.52310730,0.14091095);}
 if tile==38{return vec3<f32>(0.97115332,0.56880447,0.17783905);}
 if tile==39{return vec3<f32>(0.98772467,0.65448666,0.23805147);}
 if tile==40{return vec3<f32>(0.94377723,0.45564406,0.10972903);}
 if tile==41{return vec3<f32>(0.97953431,0.61130174,0.20058551);}
 if tile==42{return vec3<f32>(0.97046569,0.56032135,0.16506672);}
 if tile==43{return vec3<f32>(0.98204657,0.62770289,0.22244009);}
 if tile==44{return vec3<f32>(0.97249455,0.57286901,0.17500681);}
 if tile==45{return vec3<f32>(0.95632489,0.50240332,0.13588644);}
 if tile==46{return vec3<f32>(0.03848039,0.04840686,0.08996460);}
 if tile==47{return vec3<f32>(0.33696215,0.34112881,0.35018382);}
return vec3<f32>(0.3);}
fn woodlandSample(tile:i32,uv:vec2<f32>,footprint:f32)->vec3<f32>{
 let p=fract(uv)*24.0-vec2<f32>(0.5);let i=vec2<i32>(floor(p));let f=fract(p);
 let color=mix(mix(woodlandFetch(tile,i).rgb,woodlandFetch(tile,i+vec2<i32>(1,0)).rgb,f.x),mix(woodlandFetch(tile,i+vec2<i32>(0,1)).rgb,woodlandFetch(tile,i+vec2<i32>(1,1)).rgb,f.x),f.y);
 return mix(color,woodlandAverage(tile),smoothstep(1.0,8.0,footprint*24.0));
}
// END GENERATED WOODLAND MATERIALS
// BEGIN PHONE SPOTLIGHT
fn lampRow(row:u32)->vec4<f32> {
    let i=4603750u+row*4u;
    return bitcast<vec4<f32>>(vec4<u32>(woodlandStorage.pixels[i],woodlandStorage.pixels[i+1u],woodlandStorage.pixels[i+2u],woodlandStorage.pixels[i+3u]));
}
fn lampPlane(n:u32)->f32 {return lampRow(2u+n/4u)[n%4u];}
fn lampOcclusion(cell:u32,point:vec3<f32>,bias:vec2<f32>)->f32 {
    let n=3u*cell;
    let plane=vec3<f32>(lampPlane(n),lampPlane(n+1u),lampPlane(n+2u));
    return smoothstep(bias.x,bias.y,dot(plane,point));
}
fn lampBeam(point:vec3<f32>,facing:f32)->vec3<f32> {
    let info=lampRow(0u);
    if info.w<=0.0 || point.z<=0.0 || point.z>=info.z {return vec3<f32>(0.0);}
    let d=length(point);
    let cone=lampRow(1u);
    let cosine=point.z/d;
    if d>=info.z || cosine<=cone.x {return vec3<f32>(0.0);}
    // Allow for small differences between soil and collision surfaces.
    let bias=vec2<f32>(1.002,1.012)+vec2<f32>(0.018,0.085)/d;
    let cell=clamp((point.xy/point.z*cone.x/sqrt(1.0-cone.x*cone.x)+1.0)*8.0,vec2<f32>(0.),vec2<f32>(16.));
    let start=min(floor(cell),vec2<f32>(15.));
    let t=cell-start;
    let i=u32(start.y)*17u+u32(start.x);
    let shadow=mix(mix(lampOcclusion(i,point,bias),lampOcclusion(i+1u,point,bias),t.x),
                   mix(lampOcclusion(i+17u,point,bias),lampOcclusion(i+18u,point,bias),t.x),t.y);
    let axis=0.5+0.5*cosine;
    let energy=info.w*smoothstep(cone.x,cone.y,cosine)*axis*axis*(1.0-smoothstep(info.z*0.52,info.z,d));
    return vec3<f32>(0.917647,0.949020,1.0)*(0.8*energy*clamp(facing,0.0,1.0)*(1.0-shadow));
}
// END PHONE SPOTLIGHT
// BEGIN GENERATED PLANT LIGHTING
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
