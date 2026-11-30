// Distant blue-white galactic sky with fine dust, subtle drift and scintillation.
// Direction-space fields have no panorama seam or camera-translation parallax.
// Motion uses scene seconds independently of the civil-time sun/moon rotation.
float celestialHash(vec3 p) {
 return fract(sin(dot(p,vec3(127.1,311.7,74.7)))*43758.5453);
}
float celestialNoise(vec3 p) {
 vec3 cell=floor(p);
 vec3 f=fract(p);
 f=f*f*(vec3(3.0)-2.0*f);
 return mix(mix(mix(celestialHash(cell),celestialHash(cell+vec3(1.0,0.0,0.0)),f.x),mix(celestialHash(cell+vec3(0.0,1.0,0.0)),celestialHash(cell+vec3(1.0,1.0,0.0)),f.x),f.y),mix(mix(celestialHash(cell+vec3(0.0,0.0,1.0)),celestialHash(cell+vec3(1.0,0.0,1.0)),f.x),mix(celestialHash(cell+vec3(0.0,1.0,1.0)),celestialHash(cell+vec3(1.0,1.0,1.0)),f.x),f.y),f.z);
}
float celestialFilaments(vec3 p) {
 return celestialNoise(p)*0.55+celestialNoise(p*2.03+vec3(13.1))*0.28+celestialNoise(p*4.11+vec3(7.7))*0.12+celestialNoise(p*8.21)*0.05;
}
vec3 celestialStars(vec3 ray,float scale,float occupancy,float gain,float time) {
 // Tiny, fixed angular points. Independent scintillation changes brightness,
 // never their positions; pixel-footprint filtering preserves subpixel energy.
 vec3 p=ray*scale;
 vec3 cell=floor(p);
 float seed=celestialHash(cell);
 vec3 center=vec3(celestialHash(cell+vec3(17.0)),celestialHash(cell+vec3(43.0)),celestialHash(cell+vec3(91.0)))*0.5+vec3(0.25);
 float distance=length(fract(p)-center);
 float radius=mix(0.045,0.10,pow(seed,12.0));
 float footprint=length(fwidth(p))*0.5;
 float widthSquared=radius*radius+footprint*footprint;
 float core=exp(-distance*distance/widthSquared)*radius*radius/widthSquared;
 float pulse=0.5+0.5*sin(time*(1.1+seed*2.3)+seed*6.2831853);
 float shimmer=0.62+0.55*pulse+0.20*pow(pulse,6.0);
 float halo=exp(-distance*distance/(widthSquared*3.0))*0.016;
 float present=step(1.0-occupancy,celestialHash(cell+vec3(113.0)));
 vec3 tint=mix(vec3(0.60,0.74,1.0),vec3(0.96,0.98,1.0),seed);
 return tint*(core+halo)*present*gain*shimmer;
}
vec3 celestialSky(vec3 ray,float hour,float time) {
 // The distant sphere follows the day; restrained internal drift uses its own
 // clock so a fixed-midnight cheat still reveals a living, continuous sky.
 float angle=hour*0.2617993878;
 vec3 pole=normalize(vec3(0.18,0.83,0.53));
 vec3 sky=ray*cos(angle)+cross(pole,ray)*sin(angle)+pole*dot(pole,ray)*(1.0-cos(angle));
 float latitude=dot(sky,normalize(vec3(0.34,0.58,-0.74)));
 float broad=exp(-latitude*latitude*22.0);
 float ribbon=exp(-latitude*latitude*150.0);
 // Much smaller angular structure than the former close, billowing veils.
 // No rings, rays, neon contours or central portal. Dark dust gives depth.
 vec3 drift=vec3(time*0.016,-time*0.010,time*0.006);
 float haze=celestialFilaments(sky*11.0+vec3(31.0)+drift*0.3);
 float filaments=celestialFilaments(sky*29.0+vec3(71.0)+drift);
 float detail=celestialNoise(sky*97.0+vec3(103.0)+drift*1.8);
 float dust=smoothstep(0.40,0.69,celestialFilaments(sky*38.0+vec3(47.0)-drift*0.4));
 float structure=smoothstep(0.24,0.75,filaments);
 float fine=smoothstep(0.48,0.82,detail)*structure;
 float breathe=0.94+0.06*sin(time*0.32+sky.x*4.0+sky.z*5.0);
 vec3 glow=vec3(0.035,0.055,0.105)*broad*smoothstep(0.26,0.73,haze);
 glow+=vec3(0.13,0.17,0.245)*ribbon*structure*(1.0-dust*0.88)*breathe;
 glow+=vec3(0.10,0.135,0.20)*ribbon*fine*(1.0-dust)*0.45;
 vec3 stars=celestialStars(sky,155.0,0.28,0.85,time);
 stars+=celestialStars(sky+vec3(7.0),330.0,0.38,0.42,time);
 stars+=celestialStars(sky+vec3(19.0),88.0,0.055,1.45,time);
 stars+=celestialStars(sky+vec3(29.0),600.0,0.50,0.22,time)*broad;
 return glow+stars*(1.0-dust*ribbon*0.55);
}
