// Bounded dielectric ray tracing through a closed, analytically faceted solid.
// Uniform ABI is the existing WebGPU backend's common material block.
struct Uniforms {
 model:mat4x4<f32>,view:mat4x4<f32>,projection:mat4x4<f32>,mvp:mat4x4<f32>,
 color:vec4<f32>,topColor:vec4<f32>,bottomColor:vec4<f32>,params:vec4<f32>,
 vec2Data:vec4<f32>,extra:vec4<f32>,cameraAndScale:vec4<f32>,lightAndGrid:vec4<f32>,
 ambientAndLeaf:vec4<f32>,diffuseAndWater:vec4<f32>,atlasInfo:vec4<f32>,wallStoneAndWater2:vec4<f32>
};
@group(0) @binding(0) var<uniform> u:Uniforms;
struct FSIn { @location(0) uv:vec2<f32> };
struct Hit { enter:f32,leave:f32,entryNormal:vec3<f32>,exitNormal:vec3<f32> };

fn support(n:vec2<f32>)->f32 {
    let halfSize=u.model[0].xy;
    let a=abs(n);
    return dot(a,halfSize)-0.18*min(a.x,a.y);
}
fn plane(index:i32)->vec4<f32> {
    let depth=u.model[0].z;
    if(index==0){return vec4<f32>(0,0,1,0.30);}
    if(index==1){return vec4<f32>(0,0,-1,depth);}
    let ring=(index-2)/8;
    let side=(index-2)%8;
    // A step cut retains aligned pavilion facets. The split cut rotates them,
    // creating a different internal reflection pattern, not a texture overlay.
    let rotation=select(0.0,0.39269908,ring==2 && u.model[3].y>0.5);
    let angle=f32(side)*0.78539816+rotation;
    let n=vec2<f32>(cos(angle),sin(angle));
    let extent=support(n);
    if(ring==0){return vec4<f32>(n,0,extent);}
    if(ring==1){return vec4<f32>(n,u.model[0].w/0.30,extent);}
    let slope=extent*0.86/max(depth-0.07,0.1);
    return vec4<f32>(n,-slope,extent+slope*0.07);
}
fn intersect(origin:vec3<f32>,direction:vec3<f32>)->Hit {
    var near=-1e10;var far=1e10;
    var en=vec3<f32>(0,0,1);var ex=vec3<f32>(0,0,-1);
    for(var i=0;i<26;i=i+1){
        let p=plane(i);let denom=dot(p.xyz,direction);
        let distance=p.w-dot(p.xyz,origin);
        if(abs(denom)<0.000001){
            if(distance<0.0){return Hit(1,-1,en,ex);}
        } else {
            let t=distance/denom;
            if(denom<0.0 && t>near){near=t;en=normalize(p.xyz);}
            if(denom>0.0 && t<far){far=t;ex=normalize(p.xyz);}
        }
    }
    return Hit(near,far,en,ex);
}
fn fresnel(cosine:f32,etaI:f32,etaT:f32)->f32 {
    let ci=clamp(abs(cosine),0.0,1.0);
    let sinT2=(etaI/etaT)*(etaI/etaT)*(1.0-ci*ci);
    if(sinT2>=1.0){return 1.0;}
    let ct=sqrt(max(0.0,1.0-sinT2));
    let rs=(etaI*ci-etaT*ct)/max(etaI*ci+etaT*ct,0.000001);
    let rp=(etaT*ci-etaI*ct)/max(etaT*ci+etaI*ct,0.000001);
    return 0.5*(rs*rs+rp*rp);
}
// Finite rectangular studio emitters create the long reflected shine marks.
// Position, size and incident direction determine them; no painted streaks.
fn card(origin:vec3<f32>,ray:vec3<f32>,axis:vec3<f32>,size:vec2<f32>)->f32 {
    let facing=dot(ray,axis);
    if(facing<=0.00001){return 0.0;}
    let center=axis*6.0;
    let t=dot(center-origin,axis)/facing;
    if(t<=0.0){return 0.0;}
    let tangent=normalize(cross(vec3<f32>(0,0,1),axis));
    let up=cross(axis,tangent);
    let point=origin+ray*t-center;
    let xy=abs(vec2<f32>(dot(point,tangent),dot(point,up)));
    let border=0.025;
    return (1.0-smoothstep(size.x-border,size.x+border,xy.x))
         * (1.0-smoothstep(size.y-border,size.y+border,xy.y));
}
fn studio(origin:vec3<f32>,ray:vec3<f32>)->vec3<f32> {
    // UI stones share finite emitters in screen space instead of recentering
    // an identical studio on every panel. Zero scale keeps the workshop's
    // original local lighting. Intersection and absorption remain stone-local.
    let sceneScale=select(1.0,u.model[3].w,u.model[3].w>0.0);
    let lightOrigin=origin*sceneScale+vec3<f32>(u.model[2].xy,0.0);
    let key=normalize(u.lightAndGrid.xyz);
    let fill=normalize(vec3<f32>(-key.y,key.x,0.85));
    let rim=normalize(vec3<f32>(key.y,-key.x,0.30));
    var radiance=vec3<f32>(0.22,0.25,0.30)*(0.65+0.7*max(ray.z,0.0));
    radiance+=vec3<f32>(1.0,0.94,0.86)*card(lightOrigin,ray,key,vec2<f32>(3.2,0.45))*13.0;
    radiance+=vec3<f32>(0.80,0.89,1.0)*card(lightOrigin,ray,fill,vec2<f32>(0.65,2.8))*5.5;
    radiance+=vec3<f32>(1.0,0.98,0.94)*card(lightOrigin,ray,rim,vec2<f32>(2.6,0.16))*8.0;
    // Dark camera/room reflection creates facet contrast instead of uniform glow.
    radiance*=1.0-0.72*smoothstep(0.96,0.995,ray.z);
    if(ray.z < -0.0001){
        let t=(-u.model[0].z-0.2-origin.z)/ray.z;
        if(t>0.0){
            let point=origin+ray*t;
            let grid=abs(fract(point.xy*1.4)-0.5);
            let line=(1.0-smoothstep(0.012,0.023,min(grid.x,grid.y)))*select(1.0,0.0,u.model[3].z>0.5);
            radiance=mix(vec3<f32>(0.14,0.17,0.20),vec3<f32>(0.29,0.33,0.36),line);
        }
    }
    return radiance;
}
fn trace(origin:vec3<f32>,direction:vec3<f32>,hit:Hit,ior:f32)->vec3<f32> {
    let entry=origin+direction*hit.enter;
    let f=fresnel(dot(-direction,hit.entryNormal),1.0,ior);
    var result=studio(entry,reflect(direction,hit.entryNormal))*f;
    var weight=vec3<f32>(1.0-f);
    var ray=refract(direction,hit.entryNormal,1.0/ior);
    var point=entry+ray*0.0002;
    let sigma=u.color.rgb*u.model[1].y;
    for(var bounce=0;bounce<8;bounce=bounce+1){
        let next=intersect(point,ray);
        if(next.leave<=0.0 || next.leave<next.enter){break;}
        // Absorption depends on distance traveled INSIDE the stone.
        weight*=exp(-sigma*next.leave);
        point+=ray*next.leave;
        let reflectance=fresnel(dot(ray,next.exitNormal),ior,1.0);
        if(reflectance<0.99999){
            let exitRay=refract(ray,-next.exitNormal,ior);
            result+=weight*(1.0-reflectance)*studio(point,exitRay);
        }
        weight*=reflectance;
        if(max(weight.r,max(weight.g,weight.b))<0.0005){break;}
        ray=reflect(ray,next.exitNormal);
        point+=ray*0.0002;
    }
    // Any energy still trapped after the bounce budget is discarded, not added
    // as arbitrary red light. A later spectral reference will quantify this bias.
    return result;
}
fn displayTransform(linear:vec3<f32>)->vec3<f32> {
    let x=max(linear*u.model[1].w,vec3<f32>(0));
    let mapped=x/(vec3<f32>(1)+x);
    return pow(mapped,vec3<f32>(1.0/2.2));
}
@fragment fn fs_main(input:FSIn)->@location(0) vec4<f32> {
    let extent=u.model[0].xy+vec2<f32>(select(0.36,0.0,u.model[3].z>0.5));
    let pixel=(input.uv*2.0-1.0)*extent;
    let direction=normalize(vec3<f32>(u.model[2].zw,-1.0));
    let origin=vec3<f32>(pixel+direction.xy/direction.z*5.0,5.0);
    let hit=intersect(origin,direction);
    if(hit.enter<0.0 || hit.leave<hit.enter){discard;}
    if(u.model[3].x>0.5){return vec4<f32>(hit.entryNormal*0.5+0.5,1);}
    let ior=u.model[1].x;
    var color=trace(origin,direction,hit,ior);
    if(u.model[1].z>0.0){
        // Three-channel dispersion study, NOT measured spectral corundum data.
        color=vec3<f32>(trace(origin,direction,hit,ior-u.model[1].z).r,
                        color.g,trace(origin,direction,hit,ior+u.model[1].z).b);
    }
    return vec4<f32>(displayTransform(color),1);
}
