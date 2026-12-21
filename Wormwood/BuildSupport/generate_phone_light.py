"""Refresh the phone spotlight in desktop and mobile scene and plant shaders.

Run after regenerating material libraries. Keep shader interface changes
(vertex varyings and the call sites) in the checked-in pipeline sources.
"""
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1] / 'Procedures/Shaders'
BEGIN = '// BEGIN PHONE SPOTLIGHT'
END = '// END PHONE SPOTLIGHT'

# The CPU stores n/d rather than depth. Compare each of the four planes
# independently before filtering visibility, never interpolate across walls.
GLSL = """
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
"""
WGSL = """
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
"""
GL_SCENE = """
vec3 phoneEnergy=vec3(0.0);
vec3 phoneAlbedo=vec3(0.0);
void lampSurface() {
    vec4 h=lampRow(0);
    if(h.w<=0.0) return;
    // XY and W are the original homogeneous projection. Perspective
    // interpolation gives the fragment's position even on a giant face.
    vec3 p=vec3(lampClip.xy*h.xy,lampClip.z-lampRow(1).z);
    vec3 n=cross(dFdx(p),dFdy(p));
    if(lampClip.w>=lampRow(1).w-0.5) return;
    float incidence=abs(dot(n,p))/max(length(n)*length(p),1e-20);
    phoneEnergy=lampBeam(p,0.28+0.72*incidence);
}
vec3 lampBaked(vec3 rgb) {
    if(phoneEnergy.b<=0.0) return rgb;
    float peak=max(max(rgb.r,rgb.g),rgb.b);
    vec3 tint=peak>1e-6?rgb*(clamp(peak,0.4,1.0)/peak):vec3(0.4);
    return min(rgb+tint*phoneEnergy,max(rgb,vec3(1.0)));
}
vec4 lampMaterial(vec4 c,float level) {
    if(phoneEnergy.b<=0.0) return vec4(c.rgb*pow(level,1./2.2),c.a);
    // House-light level affects the venue lighting only. The actual
    // sampled albedo remains available at zero house light.
    return vec4(pow(pow(c.rgb,vec3(2.2))*level+phoneAlbedo*phoneEnergy,vec3(1./2.2)),c.a);
}
"""
WG_SCENE = """
var<private> phoneEnergy:vec3<f32>;
var<private> phoneAlbedo:vec3<f32>;
fn lampSurface(clip:vec4<f32>) {
    let h=lampRow(0u);
    let p=vec3<f32>(clip.xy*h.xy,clip.z-lampRow(1u).z);
    let n=cross(dpdx(p),dpdy(p));
    if h.w<=0.0 || clip.w>=lampRow(1u).w-0.5 {return;}
    let incidence=abs(dot(n,p))/max(length(n)*length(p),1e-20);
    phoneEnergy=lampBeam(p,0.28+0.72*incidence);
}
fn lampBaked(rgb:vec3<f32>)->vec3<f32> {
    if phoneEnergy.b<=0.0 {return rgb;}
    let peak=max(max(rgb.r,rgb.g),rgb.b);
    var tint=vec3<f32>(0.4);
    if peak>1e-6 {tint=rgb*(clamp(peak,0.4,1.0)/peak);}
    return min(rgb+tint*phoneEnergy,max(rgb,vec3<f32>(1.0)));
}
fn lampMaterial(c:vec4<f32>,level:f32)->vec4<f32> {
    if phoneEnergy.b<=0.0 {return vec4<f32>(c.rgb*pow(level,1./2.2),c.a);}
    // The phone illuminates the sampled finish independently of house lights.
    return vec4<f32>(pow(pow(c.rgb,vec3<f32>(2.2))*level+phoneAlbedo*phoneEnergy,vec3<f32>(1./2.2)),c.a);
}
"""

def helper(wg, vk, plant):
    source='woodlandStorage' if plant else 'playerTexture'
    if wg:
        head="""fn lampRow(row:u32)->vec4<f32> {
    let i=4603750u+row*4u;
    return bitcast<vec4<f32>>(vec4<u32>(SRC.pixels[i],SRC.pixels[i+1u],SRC.pixels[i+2u],SRC.pixels[i+3u]));
}""".replace('SRC',source)
        return head+WGSL+('' if plant else WG_SCENE)
    head=('layout(location='+('8' if plant else '5')+') ' if vk else '')+'in vec4 lampClip;\n'
    if vk:
        head+="""vec4 lampRow(int row) {
    int i=4603750+row*4;
    return uintBitsToFloat(uvec4(SRC.pixels[i],SRC.pixels[i+1],SRC.pixels[i+2],SRC.pixels[i+3]));
}""".replace('SRC',source)
    else:
        head+="uniform vec4 phoneLamp[219];\nvec4 lampRow(int row){return phoneLamp[row];}"
    return head+GLSL+('' if plant else GL_SCENE)

for name in ['triangle.wgsl','triangle.frag','triangle.gl.frag','scene.ios.frag',
             'vegetation.wgsl','vegetation.frag','vegetation.gl.frag','vegetation.ios.frag']:
    path=ROOT/name
    text=path.read_text()
    wg=name.endswith('.wgsl')
    vk=name in ('triangle.frag','vegetation.frag')
    plant=name.startswith('vegetation')
    code=BEGIN+'\n'+helper(wg,vk,plant)+END
    if BEGIN in text:
        text=text[:text.index(BEGIN)]+code+text[text.index(END)+len(END):]
    else:
        anchor='// BEGIN GENERATED PLANT LIGHTING' if plant else ('fn playerSample(' if wg else 'vec4 colorEmotion(')
        i=text.index(anchor)
        text=text[:i]+code+'\n'+text[i:]
    if not plant:
        # The camera feed has no held phone. Only instrument the scene copies
        # of these generated libraries, keeping camera shaders independent.
        a,b=text.split(END,1)
        b=re.sub(r'(\balbedo=pow\((?:exterior|table|carpet)Map\(0,[^;]*;)(?!phoneAlbedo=albedo;)',r'\1phoneAlbedo=albedo;',b)
        b=re.sub(r'return vec4(?:<f32>)?\(c.rgb\*pow\(level,1./2.2\),c.a\);','return lampMaterial(c,level);',b)
        text=a+END+b
    if text!=path.read_text():
        path.write_text(text)

