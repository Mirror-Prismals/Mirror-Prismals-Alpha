#version 450
// Ported Cardinal water optics; continuous geometry, no cell slope IDs.
layout(std140,set=0,binding=0) uniform WaterUniforms {
 mat4 view; mat4 projection; vec4 camera_time; vec4 resolution_murkiness; vec4 light_sky;
 vec4 sky_top_neutral; vec4 sky_bottom_reflection; vec4 up_ripple_count;
 vec4 tangent_u; vec4 tangent_v; vec4 micro_phase; vec4 chart_origin; vec4 ripples[64];
} u;
layout(location=0) in vec3 v_position; layout(location=1) in vec3 v_shading_normal;
layout(location=2) in vec3 v_geometric_normal; layout(location=3) in vec3 v_axis_normal;
layout(location=4) in vec4 v_uv_flow; layout(location=5) in vec2 v_depth; layout(location=6) flat in vec2 v_class_flags;
layout(set=0,binding=1) uniform sampler2D scene_color;layout(set=0,binding=2) uniform sampler2D reflection_color;layout(set=0,binding=3) uniform sampler2D scene_depth;
layout(location=0) out vec4 out_color;
// Fine optical detail is evaluated per pixel, never on the moving coarse mesh.
// Fade frequencies that the pixel footprint cannot resolve.
float wave_filter(vec2 k,vec2 dx,vec2 dy){
 return 1.0-smoothstep(1.5707963,3.1415927,abs(dot(k,dx))+abs(dot(k,dy)));
}
// Deep-water gravity/capillary dispersion; metre/second units.
vec2 spectrum_wave(vec2 p,vec2 dx,vec2 dy,vec2 k,float phase,float height){
 float magnitude=length(k);
 float omega=sqrt(9.81*magnitude+0.000074*magnitude*magnitude*magnitude);
 return k*(height*cos(dot(p,k)+phase-omega*u.camera_time.w)*wave_filter(k,dx,dy));
}
float gust_hash(vec2 p){return fract(sin(dot(p,vec2(127.1,311.7)))*43758.5453);}
float gust_noise(vec2 p){
 vec2 cell=floor(p),f=fract(p),w=f*f*(vec2(3.0)-2.0*f);
 return mix(mix(gust_hash(cell),gust_hash(cell+vec2(1.0,0.0)),w.x),mix(gust_hash(cell+vec2(0.0,1.0)),gust_hash(cell+vec2(1.0)),w.x),w.y);
}
vec2 optical_gradient(vec2 p,vec2 dx,vec2 dy,bool ripples){
 // Dispersive crossing spectrum; integer combinations preserve wrapped origin phases.
 vec2 a=vec2(1.0,0.7)*2.5;
 vec2 b=mat2(cos(1.5),sin(1.5),-sin(1.5),cos(1.5))*a*1.8;
 vec2 c=mat2(cos(2.2),sin(2.2),-sin(2.2),cos(2.2))*b*(8.75/4.5);
 float pa=u.micro_phase.x,pb=u.micro_phase.y,pc=u.micro_phase.z;
 vec2 gradient=vec2(0.0);
 gradient+=spectrum_wave(p,dx,dy,a,pa,0.031);
 gradient+=spectrum_wave(p,dx,dy,b,pb,0.012);
 gradient+=spectrum_wave(p,dx,dy,c,pc,0.008);
 gradient+=spectrum_wave(p,dx,dy,a+b,pa+pb+1.17,0.008);
 gradient+=spectrum_wave(p,dx,dy,a-b,pa-pb+2.31,0.009);
 gradient+=spectrum_wave(p,dx,dy,a+c,pa+pc+4.13,0.004);
 gradient+=spectrum_wave(p,dx,dy,a-c,pa-pc+0.73,0.005);
 gradient+=spectrum_wave(p,dx,dy,b+c,pb+pc+3.41,0.003);
 gradient+=spectrum_wave(p,dx,dy,b-c,pb-pc+5.19,0.004);
 vec2 world=p+u.chart_origin.xy;
 vec2 wind_coordinate=world*0.055-vec2(0.031,0.019)*u.camera_time.w;
 float gust=gust_noise(wind_coordinate),cross_gust=gust_noise(wind_coordinate*2.17+vec2(19.3,7.1));
 float angle=(cross_gust-0.5)*0.7;
 gradient=mat2(cos(angle),sin(angle),-sin(angle),cos(angle))*gradient*(0.35+1.05*gust);
 if(ripples){
  float ripple_filter=1.0-smoothstep(1.5707963,3.1415927,10.5*(length(dx)+length(dy)));
  int count=min(64,int(max(0.0,u.up_ripple_count.w)));
  for(int i=0;i<count;++i){vec4 r=u.ripples[i];vec2 delta=p-r.xy;float distance=length(delta);
   float age=max(0.0,r.z);float offset=distance-age*2.65;
   float slope=(10.5*cos(offset*10.5)-6.8*offset*sin(offset*10.5))*exp(-offset*offset*3.4-age*0.72)*max(0.0,r.w)*0.055;
   gradient+=delta/max(distance,0.0001)*slope*ripple_filter;
  }
 }
 return gradient;
}
float amplitude(int kind){if(kind==1)return 0.78;if(kind==3)return 1.12;if(kind==4)return 1.32;return 1.0;}
vec3 facing(vec3 n,vec3 ray){return dot(n,-ray)<0.0?-n:n;}
layout(location=7) in float v_roof_cover;
void main(){
 vec2 uv_dx=dFdx(v_uv_flow.xy);vec2 uv_dy=dFdy(v_uv_flow.xy);
 // Screen-space distortion must shrink with projected water depth.
 float view_range=length(v_position-u.camera_time.xyz);
 float detail=1.0-smoothstep(18.0,140.0,view_range);
 vec3 ray=normalize(v_position-u.camera_time.xyz);vec3 base=normalize(v_shading_normal);
 vec2 slope=detail*optical_gradient(v_uv_flow.xy,uv_dx,uv_dy,int(round(v_class_flags.x))<5)*amplitude(int(round(v_class_flags.x)));
 if(abs(dot(normalize(v_geometric_normal),normalize(u.up_ripple_count.xyz)))>0.05)
  base=normalize(base/max(abs(dot(base,normalize(u.up_ripple_count.xyz))),0.0001)-u.tangent_u.xyz*slope.x-u.tangent_v.xyz*slope.y);
 vec3 normal=facing(base,ray);
 vec3 geometric=facing(normalize(v_geometric_normal),ray);vec3 axis=facing(normalize(v_axis_normal),ray);
 vec3 up=normalize(u.up_ripple_count.xyz);vec3 bend=refract(ray,geometric,1.0/1.33);
 float depth=clamp(abs(dot(geometric,up))>0.05?v_depth.x/max(abs(dot(bend,up)),0.12):v_depth.y/max(abs(dot(bend,axis)),0.12),0.05,24.0);
 vec3 absorption=exp(-depth*clamp(u.resolution_murkiness.z,0.0,1.0)*vec3(0.5,0.25,0.1));
 vec2 resolution=max(u.resolution_murkiness.xy,vec2(1.0));vec2 base_uv=clamp(gl_FragCoord.xy/resolution,vec2(0.001),vec2(0.999));
 if((gl_FragCoord.z-textureLod(scene_depth,base_uv,0.0).r)*u.micro_phase.w>0.0)discard;
 uint flags=uint(max(0.0,round(v_class_flags.y)));bool covered=(flags&1u)!=0u;vec3 local;
 if(covered || detail<=0.0)local=textureLod(scene_color,base_uv,0.0).rgb;
 else {vec3 red=normalize((u.view*vec4(refract(ray,normal,1.0/1.31),0.0)).xyz);
 vec3 blue=normalize((u.view*vec4(refract(ray,normal,1.0/1.35),0.0)).xyz);float pixels=clamp(depth*22.0,1.0,96.0)*detail*min(1.0,18.0/max(view_range,0.01));
 vec2 red_uv=clamp(base_uv+vec2(red.x,red.y*u.resolution_murkiness.w)*pixels/resolution,vec2(0.001),vec2(0.999));
 vec2 blue_uv=clamp(base_uv+vec2(blue.x,blue.y*u.resolution_murkiness.w)*pixels/resolution,vec2(0.001),vec2(0.999));
 vec3 a=textureLod(scene_color,red_uv,0.0).rgb;vec3 b=textureLod(scene_color,blue_uv,0.0).rgb;local=vec3(a.r,(a.g+b.g)*0.5,b.b);}
 // Scattering and specular require incident light; water is not emissive.
 float exposure=u.tangent_u.w>0.5?1.0:1.0-clamp(v_roof_cover,0.0,1.0);
 float sky_luminance=max(u.sky_top_neutral.r,max(u.sky_top_neutral.g,u.sky_top_neutral.b));
 float incident=u.tangent_u.w>0.5?1.0:clamp(sky_luminance,0.0,1.0)*exposure;
 vec3 refracted=local*absorption+(vec3(1.0)-absorption)*0.15*incident;vec3 reflection=reflect(ray,normal);
 vec3 reflected_view=normalize((u.view*vec4(reflection,0.0)).xyz);float elevation=max(0.0,dot(reflection,up));
 vec3 neutral=mix(vec3(0.88,0.93,0.98),vec3(0.98,0.99,1.0),elevation);
 float night=u.tangent_u.w>0.5?0.0:clamp(u.chart_origin.z,0.0,1.0);
 vec3 live=mix(u.sky_bottom_reflection.rgb,u.sky_top_neutral.rgb,elevation)*mix(1.0,0.22,night);
 float sky_weight=clamp(u.light_sky.w,0.0,1.0);float neutral_weight=(1.0-sky_weight)*clamp(u.sky_top_neutral.w,0.0,1.0);
 float opacity=sky_weight+neutral_weight;vec3 sky=(neutral*neutral_weight+live*sky_weight)/max(opacity,0.0001);
 if(u.sky_bottom_reflection.w>0.5&&!covered&&detail>0.0){vec2 uv=clamp(base_uv+vec2(reflected_view.x,reflected_view.y*u.resolution_murkiness.w)*(0.03*detail),vec2(0.001),vec2(0.999));
 sky=mix(sky,textureLod(reflection_color,uv,0.0).rgb,0.6*detail);opacity=mix(opacity,1.0,0.6*detail);}
 // Preserve reflected colors without the later Cardinal blue tint.
 float fresnel=0.02+0.98*pow(1.0-max(dot(-ray,normal),0.0),5.0);float spec=pow(max(dot(reflect(ray,normal),normalize(u.light_sky.xyz)),0.0),128.0);
 vec3 moon=vec3(0.804,0.843,0.914)*spec*0.16*night*exposure;
 vec3 color=mix(refracted,sky*exposure,clamp(fresnel*opacity,0.0,1.0))+vec3(spec*0.5*incident*(1.0-night))+moon;
 if(int(round(v_class_flags.x))==3&&length(v_uv_flow.zw)>0.1){vec2 direction=normalize(v_uv_flow.zw);vec2 across=vec2(-direction.y,direction.x);
 vec2 river_uv=v_uv_flow.xy+u.chart_origin.xy;
 float along=dot(river_uv,direction);float side=dot(river_uv,across);float t=u.camera_time.w;
 float broad=sin(along*0.82-t*2.15+sin(side*0.31)*0.75);float fine=sin(along*1.73-t*3.41+sin(side*0.57+t*0.19));
 color=clamp(color*(1.0+(broad*0.65+fine*0.35)*0.065*detail),vec3(0.0),vec3(1.0));}
 // RGB already combines transmission and reflection; compose it once.
 if(u.tangent_v.w>0.5&&u.tangent_u.w<0.5){color*=1.0-smoothstep(24.0,34.0,view_range);}
 out_color=vec4(color,1.0);
}
