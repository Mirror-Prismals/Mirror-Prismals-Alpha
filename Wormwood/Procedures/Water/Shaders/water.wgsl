// Cardinal water optics port. Continuous normals/depth replace cell slope IDs.
struct Uniforms {
    view:mat4x4<f32>, projection:mat4x4<f32>,
    camera_time:vec4<f32>, resolution_murkiness:vec4<f32>, light_sky:vec4<f32>,
    sky_top_neutral:vec4<f32>, sky_bottom_reflection:vec4<f32>, up_ripple_count:vec4<f32>,
    tangent_u:vec4<f32>, tangent_v:vec4<f32>, micro_phase:vec4<f32>, chart_origin:vec4<f32>, ripples:array<vec4<f32>,64>,
};
@group(0) @binding(0) var<uniform> u:Uniforms;
@group(0) @binding(1) var scene_sampler:sampler;
@group(0) @binding(2) var scene_color:texture_2d<f32>;
@group(0) @binding(3) var reflection_color:texture_2d<f32>;
@group(0) @binding(4) var scene_depth:texture_depth_2d;
struct VertexIn {
    @location(0) position:vec4<f32>, @location(1) shading_normal:vec4<f32>,
    @location(2) geometric_normal:vec4<f32>, @location(3) axis_normal:vec4<f32>,
    @location(4) uv_flow:vec4<f32>, @location(5) depth_class_flags:vec4<f32>,
};
struct Varying {
    @builtin(position) clip:vec4<f32>, @location(0) position:vec3<f32>,
    @location(1) shading_normal:vec3<f32>, @location(2) geometric_normal:vec3<f32>,
    @location(3) axis_normal:vec3<f32>, @location(4) uv_flow:vec4<f32>,
    @location(5) depth:vec2<f32>, @location(6) @interpolate(flat) class_flags:vec2<f32>,
    @location(7) roof_cover:f32,
};
// Evaluate fine normals at the pixel's water coordinate, with footprint filtering.
fn wave_filter(k:vec2<f32>,dx:vec2<f32>,dy:vec2<f32>)->f32 {
    return 1.0-smoothstep(1.5707963,3.1415927,abs(dot(k,dx))+abs(dot(k,dy)));
}
// Deep-water gravity/capillary dispersion; metre/second units.
fn spectrum_wave(p:vec2<f32>,dx:vec2<f32>,dy:vec2<f32>,k:vec2<f32>,phase:f32,height:f32)->vec2<f32>{
    let magnitude=length(k);
    let omega=sqrt(9.81*magnitude+0.000074*magnitude*magnitude*magnitude);
    return k*(height*cos(dot(p,k)+phase-omega*u.camera_time.w)*wave_filter(k,dx,dy));
}
fn gust_hash(p:vec2<f32>)->f32 {return fract(sin(dot(p,vec2<f32>(127.1,311.7)))*43758.5453);}
fn gust_noise(p:vec2<f32>)->f32 {
 let cell=floor(p);let f=fract(p);let w=f*f*(vec2<f32>(3.0)-2.0*f);
 return mix(mix(gust_hash(cell),gust_hash(cell+vec2<f32>(1.0,0.0)),w.x),mix(gust_hash(cell+vec2<f32>(0.0,1.0)),gust_hash(cell+vec2<f32>(1.0)),w.x),w.y);
}
fn optical_gradient(p:vec2<f32>,dx:vec2<f32>,dy:vec2<f32>,ripples:bool)->vec2<f32> {
    // Dispersive crossing wave spectrum: interference forms travelling groups.
    // Integer wave-vector combinations retain exact wrapped origin compensation.
    let a=vec2<f32>(1.0,0.7)*2.5;
    let b=mat2x2<f32>(vec2<f32>(cos(1.5),sin(1.5)),vec2<f32>(-sin(1.5),cos(1.5)))*a*1.8;
    let c=mat2x2<f32>(vec2<f32>(cos(2.2),sin(2.2)),vec2<f32>(-sin(2.2),cos(2.2)))*b*(8.75/4.5);
    let pa=u.micro_phase.x;let pb=u.micro_phase.y;let pc=u.micro_phase.z;
    var gradient=vec2<f32>(0.0);
    gradient=gradient+spectrum_wave(p,dx,dy,a,pa,0.031);
    gradient=gradient+spectrum_wave(p,dx,dy,b,pb,0.012);
    gradient=gradient+spectrum_wave(p,dx,dy,c,pc,0.008);
    gradient=gradient+spectrum_wave(p,dx,dy,a+b,pa+pb+1.17,0.008);
    gradient=gradient+spectrum_wave(p,dx,dy,a-b,pa-pb+2.31,0.009);
    gradient=gradient+spectrum_wave(p,dx,dy,a+c,pa+pc+4.13,0.004);
    gradient=gradient+spectrum_wave(p,dx,dy,a-c,pa-pc+0.73,0.005);
    gradient=gradient+spectrum_wave(p,dx,dy,b+c,pb+pc+3.41,0.003);
    gradient=gradient+spectrum_wave(p,dx,dy,b-c,pb-pc+5.19,0.004);
    // Advected 8–30 metre gust patches, smooth in space and time.
    let world=p+u.chart_origin.xy;
    let wind_coordinate=world*0.055-vec2<f32>(0.031,0.019)*u.camera_time.w;
    let gust=gust_noise(wind_coordinate);
    let cross_gust=gust_noise(wind_coordinate*2.17+vec2<f32>(19.3,7.1));
    let angle=(cross_gust-0.5)*0.7;let turn=mat2x2<f32>(vec2<f32>(cos(angle),sin(angle)),vec2<f32>(-sin(angle),cos(angle)));
    gradient=turn*gradient*(0.35+1.05*gust);
    if(ripples){
        let ripple_filter=1.0-smoothstep(1.5707963,3.1415927,10.5*(length(dx)+length(dy)));
        let count=min(64u,u32(max(0.0,u.up_ripple_count.w)));
        for(var i=0u;i<count;i=i+1u){
            let r=u.ripples[i];let delta=p-r.xy;let distance=length(delta);let age=max(0.0,r.z);let offset=distance-age*2.65;
            let slope=(10.5*cos(offset*10.5)-6.8*offset*sin(offset*10.5))*exp(-offset*offset*3.4-age*0.72)*max(0.0,r.w)*0.055;
            gradient=gradient+delta/max(distance,0.0001)*slope*ripple_filter;
        }
    }
    return gradient;
}
fn amplitude(kind:i32)->f32 {
    if(kind==1){return 0.78;}if(kind==3){return 1.12;}if(kind==4){return 1.32;}return 1.0;
}
@vertex fn vs_main(input:VertexIn)->Varying {
    var out:Varying;
    // Keep the physical mesh; micro ripples no longer displace its coarse vertices.
    let position=input.position.xyz;let normal=normalize(input.shading_normal.xyz);
    let geometric=normalize(input.geometric_normal.xyz);
    out.clip=u.projection*u.view*vec4<f32>(position,1.0);out.position=position;
    out.shading_normal=normal;out.geometric_normal=geometric;out.axis_normal=normalize(input.axis_normal.xyz);
    out.roof_cover=input.shading_normal.w;out.uv_flow=input.uv_flow;out.depth=input.depth_class_flags.xy;out.class_flags=input.depth_class_flags.zw;
    return out;
}
fn facing(n:vec3<f32>,ray:vec3<f32>)->vec3<f32>{return select(n,-n,dot(n,-ray)<0.0);}
@fragment fn fs_main(input:Varying)->@location(0) vec4<f32> {
    let uv_dx=dpdx(input.uv_flow.xy);let uv_dy=dpdy(input.uv_flow.xy);
    // Evaluate quad derivatives before divergence, then skip ripple, refraction
    // and lighting work for fragments already hidden by the opaque scene.
    let opaque_depth=textureLoad(scene_depth,vec2<i32>(input.clip.xy),0);
    if((input.clip.z-opaque_depth)*u.micro_phase.w>0.0){discard;}
    // Screen-space distortion must shrink with projected water depth.
    let view_range=length(input.position-u.camera_time.xyz);
    let detail=1.0-smoothstep(18.0,140.0,view_range);
    let ray=normalize(input.position-u.camera_time.xyz);var base=normalize(input.shading_normal);
    let slope=detail*optical_gradient(input.uv_flow.xy,uv_dx,uv_dy,i32(round(input.class_flags.x))<5)*amplitude(i32(round(input.class_flags.x)));
    if(abs(dot(normalize(input.geometric_normal),normalize(u.up_ripple_count.xyz)))>0.05){
        base=normalize(base/max(abs(dot(base,normalize(u.up_ripple_count.xyz))),0.0001)-u.tangent_u.xyz*slope.x-u.tangent_v.xyz*slope.y);
    }
    let normal=facing(base,ray);
    let geometric=facing(normalize(input.geometric_normal),ray);let axis=facing(normalize(input.axis_normal),ray);
    let up=normalize(u.up_ripple_count.xyz);let bend=refract(ray,geometric,1.0/1.33);
    let body=input.depth.y/max(abs(dot(bend,axis)),0.12);
    let top=input.depth.x/max(abs(dot(bend,up)),0.12);
    let depth=clamp(select(body,top,abs(dot(geometric,up))>0.05),0.05,24.0);
    let absorption=exp(-depth*clamp(u.resolution_murkiness.z,0.0,1.0)*vec3<f32>(0.5,0.25,0.1));
    let resolution=max(u.resolution_murkiness.xy,vec2<f32>(1.0));
    let base_uv=clamp(input.clip.xy/resolution,vec2<f32>(0.001),vec2<f32>(0.999));
    let flags=u32(max(0.0,round(input.class_flags.y)));let covered=(flags&1u)!=0u;
    var local:vec3<f32>;
    if(covered || detail<=0.0){local=textureSampleLevel(scene_color,scene_sampler,base_uv,0.0).rgb;}
    else{
        let red=normalize((u.view*vec4<f32>(refract(ray,normal,1.0/1.31),0.0)).xyz);
        let blue=normalize((u.view*vec4<f32>(refract(ray,normal,1.0/1.35),0.0)).xyz);
        let pixels=clamp(depth*22.0,1.0,96.0)*detail*min(1.0,18.0/max(view_range,0.01));
        let red_uv=clamp(base_uv+vec2<f32>(red.x,red.y*u.resolution_murkiness.w)*pixels/resolution,vec2<f32>(0.001),vec2<f32>(0.999));
        let blue_uv=clamp(base_uv+vec2<f32>(blue.x,blue.y*u.resolution_murkiness.w)*pixels/resolution,vec2<f32>(0.001),vec2<f32>(0.999));
        let a=textureSampleLevel(scene_color,scene_sampler,red_uv,0.0).rgb;
        let b=textureSampleLevel(scene_color,scene_sampler,blue_uv,0.0).rgb;
        local=vec3<f32>(a.r,(a.g+b.g)*0.5,b.b);
    }
    // Scattering and specular require incident light; water is not emissive.
    let exposure=select(1.0-clamp(input.roof_cover,0.0,1.0),1.0,u.tangent_u.w>0.5);
    let sky_luminance=max(u.sky_top_neutral.r,max(u.sky_top_neutral.g,u.sky_top_neutral.b));
    let incident=select(clamp(sky_luminance,0.0,1.0)*exposure,1.0,u.tangent_u.w>0.5);
    let refracted=local*absorption+(vec3<f32>(1.0)-absorption)*0.15*incident;
    let reflection=reflect(ray,normal);let reflected_view=normalize((u.view*vec4<f32>(reflection,0.0)).xyz);
    let elevation=max(0.0,dot(reflection,up));
    let neutral=mix(vec3<f32>(0.88,0.93,0.98),vec3<f32>(0.98,0.99,1.0),elevation);
    let night=select(clamp(u.chart_origin.z,0.0,1.0),0.0,u.tangent_u.w>0.5);
    let live=mix(u.sky_bottom_reflection.rgb,u.sky_top_neutral.rgb,elevation)*mix(1.0,0.22,night);
    let sky_weight=clamp(u.light_sky.w,0.0,1.0);let neutral_weight=(1.0-sky_weight)*clamp(u.sky_top_neutral.w,0.0,1.0);
    var opacity=sky_weight+neutral_weight;var sky=(neutral*neutral_weight+live*sky_weight)/max(opacity,0.0001);
    if(u.sky_bottom_reflection.w>0.5&&!covered&&detail>0.0){
        let uv=clamp(base_uv+vec2<f32>(reflected_view.x,reflected_view.y*u.resolution_murkiness.w)*(0.03*detail),vec2<f32>(0.001),vec2<f32>(0.999));
        sky=mix(sky,textureSampleLevel(reflection_color,scene_sampler,uv,0.0).rgb,0.6*detail);opacity=mix(opacity,1.0,0.6*detail);
    }
    // Preserve reflected colors without the later Cardinal blue tint.
    let fresnel=0.02+0.98*pow(1.0-max(dot(-ray,normal),0.0),5.0);
    let spec=pow(max(dot(reflect(ray,normal),normalize(u.light_sky.xyz)),0.0),128.0);
    // Localized moon glitter follows the same primary direction as the night sky.
    // Artistic radiance scale; no astronomical phase/cloud-occlusion claim.
    let moon=vec3<f32>(0.804,0.843,0.914)*spec*0.16*night*exposure;
    var color=mix(refracted,sky*exposure,clamp(fresnel*opacity,0.0,1.0))+vec3<f32>(spec*0.5*incident*(1.0-night))+moon;
    if(i32(round(input.class_flags.x))==3&&length(input.uv_flow.zw)>0.1){
        let direction=normalize(input.uv_flow.zw);let across=vec2<f32>(-direction.y,direction.x);
        let river_uv=input.uv_flow.xy+u.chart_origin.xy;
        let along=dot(river_uv,direction);let side=dot(river_uv,across);let t=u.camera_time.w;
        let broad=sin(along*0.82-t*2.15+sin(side*0.31)*0.75);
        let fine=sin(along*1.73-t*3.41+sin(side*0.57+t*0.19));
        color=clamp(color*(1.0+(broad*0.65+fine*0.35)*0.065*detail),vec3<f32>(0.0),vec3<f32>(1.0));
    }
    // RGB already contains transmitted scene plus Fresnel reflection.
    // The composite must use this complete result once; low layer alpha would
    // suppress refraction, waves and reflected highlights a second time.
    if(u.tangent_v.w>0.5 && u.tangent_u.w<0.5){color=color*(1.0-smoothstep(24.0,34.0,view_range));}
    return vec4<f32>(color,1.0);
}
