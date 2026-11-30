// Cardinal red-wave fan: cubic Bezier lanes, three copies, 0.01 phase spacing.
// Parameters: hue. Flow speed and cube sizes are editable here.
const color_a=vec3f(0.5,0.0,0.0);const color_b=vec3f(0.25,0.0,0.0);
fn curve(t:f32)->vec2f{let u=1.0-t;return vec2f(u*u*u+1.5*u*u*t+1.5*u*t*t+0.2*t*t*t,-u*u*u-1.2*u*u*t+1.2*u*t*t+t*t*t);}
fn background(uv:vec2f,time:f32,resolution:vec2f)->vec4f{
 let aspect=resolution.x/resolution.y;let pos=vec2f((uv.x*2.0-1.0)*max(1.0,aspect),(1.0-uv.y*2.0)/min(1.0,aspect));
 let tint_a=background_hue(color_a,frame.parameters.x);let tint_b=background_hue(color_b,frame.parameters.x);
 let flow=time*(0.003+min(frame.levels.x,1.0)*0.005);var color=mix(tint_a,tint_b,uv.y);
 // Invert the monotone Y curve, then inspect the closest authored steps.
 var t=clamp((pos.y+1.0)*0.5,0.0,1.0);for(var i=0;i<4;i++){let h=0.0005;let slope=(curve(t+h).y-curve(t-h).y)/(2.0*h);t=clamp(t-(curve(t).y-pos.y)/max(0.1,slope),0.0,1.0);}
 let step=floor((t-flow)*100.0);
 for(var c=-1;c<=1;c++){for(var j=-1;j<=1;j++){let at=fract((step+f32(j))*0.01+flow);let shape=curve(at);let start=(pos.x-f32(c)*0.07)/max(shape.x,0.001);let lane=round((start+1.0)/ (2.0/7.0));let origin=-1.0+lane*(2.0/7.0);let center=vec2f(origin*shape.x+f32(c)*0.07,shape.y);let size=0.02*mix(2.0,0.5,(shape.y+1.0)*0.5);let local=(pos-center)/size;if(max(abs(local.x),abs(local.y))<1.0){let phase=0.5+0.5*sin(time*select(0.5,0.18,c!=0)+lane*1.7+step*0.23);color=mix(tint_a,tint_b,select(phase,1.0-phase,c!=0));color+=select(-0.03,0.10,local.y>0.6);}}}
 return vec4f(color,1.0);
}
