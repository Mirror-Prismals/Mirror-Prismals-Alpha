// Compact transcription of the supplied JavaScript DSP, kept independently
// from the Rust implementation for numerical parity fixtures. No audio input.
const TAU=2*Math.PI,clamp=(x,a,b)=>Math.max(a,Math.min(b,x));
const defaults={running:false,sustain:true,rate:180,drive:.46,yield:.42,coupling:.58,recovery:0,loss:.018,level:.18};
class Material {
 constructor(){for(const [key,n] of [['x',6],['v',6],['f',6],['rest',7],['hard',7],['k',7],['shape',6]])this[key]=new Float64Array(n);this.base=[1,.81,1.12,.92,1.18,.86,1.06];this.mass=[1,1.08,.93,1.13,.96,1.03];this.eta=1.4;this.reset();}
 reset(){for(const a of [this.x,this.v,this.rest,this.hard,this.shape])a.fill(0);this.plasticLoss=0;}
 stiffness(c){for(let j=0;j<7;j++)this.k[j]=this.base[j]*((j===0||j===6)?1:.25+1.75*c)*(1+2.5*this.hard[j]);}
 equilibrium(c){this.stiffness(c);const z=Math.sqrt(3*this.eta),strain=y=>2/z*Math.sinh(Math.asinh(1.5*z*y)/3);let lo=-100,hi=100;for(let it=0;it<48;it++){const tension=(lo+hi)/2;let total=0;for(let j=0;j<7;j++)total+=this.rest[j]+strain(tension/this.k[j]);if(total>0)hi=tension;else lo=tension;}let position=0,tension=(lo+hi)/2;for(let j=0;j<6;j++){position+=this.rest[j]+strain(tension/this.k[j]);this.shape[j]=position;}}
 quiet(c){this.equilibrium(c);this.x.set(this.shape);this.v.fill(0);}
 strike(strength,at=1){at=clamp(Math.round(at),0,5);this.v[at]+=.12+1.6*strength;if(at<5)this.v[at+1]-=.07+.48*strength;}
 step(h,seconds,p){const recover=Math.exp(-3*p.recovery*p.recovery*seconds),threshold=.018+.65*p.yield*p.yield;this.f.fill(0);for(let j=0;j<7;j++){
 this.rest[j]*=recover;this.hard[j]*=recover;const connection=(j===0||j===6)?1:.25+1.75*p.coupling,base=this.base[j]*connection;let k=base*(1+2.5*this.hard[j]);let e=(j===6?0:this.x[j])-(j===0?0:this.x[j-1])-this.rest[j];const limit=threshold*(.90+.035*j)*(1+.65*this.hard[j]);
 if(Math.abs(e)>limit){const shift=Math.sign(e)*(Math.abs(e)-limit)*(1-Math.exp(-8*h));const next=clamp(this.rest[j]+shift,-.65,.65),dp=next-this.rest[j],e2=e-dp;const before=.5*e*e+.25*this.eta*e*e*e*e,after=.5*e2*e2+.25*this.eta*e2*e2*e2*e2,released=Math.max(0,k*(before-after));const wanted=1.8*Math.abs(dp)*(1-this.hard[j]),budget=.45*released/(2.5*base*after+1e-20),dh=Math.min(1-this.hard[j],wanted,budget);this.hard[j]+=dh;this.rest[j]=next;e=e2;this.plasticLoss+=Math.max(0,released-2.5*base*dh*after);k=base*(1+2.5*this.hard[j]);}
 this.k[j]=k;const force=k*(e+this.eta*e*e*e);if(j>0)this.f[j-1]+=force;if(j<6)this.f[j]-=force;
 }if(p.sustain&&p.drive>0){const target=.025+.72*p.drive*p.drive,speed=this.v[1],ratio=speed/target;this.f[1]+=(.12+1.7*p.drive)*speed*(1-ratio*ratio)/(1+ratio*ratio);}const damp=Math.exp(-p.loss*h);for(let i=0;i<6;i++){this.v[i]=(this.v[i]+h*this.f[i]/this.mass[i])*damp;this.x[i]+=h*this.v[i];}}
}
class Renderer {
 constructor(sr){this.sr=sr;this.p={...defaults};this.s={...defaults};this.material=new Material;this.smooth=1-Math.exp(-1/(.025*sr));this.dc=Math.exp(-TAU*12/sr);this.clearFilters();this.material.stiffness(this.p.coupling);}
 clearFilters(){this.oldL=this.oldR=this.hpL=this.hpR=this.fade=0;}
 reset(){this.material.reset();this.material.stiffness(this.p.coupling);this.clearFilters();if(this.p.sustain)this.material.v[1]=.006;}
 quiet(){this.p.sustain=this.s.sustain=false;this.material.quiet(this.s.coupling);this.clearFilters();}
 configure(m){const was=this.p.running,sustain=this.p.sustain;Object.assign(this.p,m);this.s.sustain=this.p.sustain;if(!was)Object.assign(this.s,this.p);if((!sustain&&this.p.sustain)||(!was&&this.p.running)){if(this.p.sustain&&this.material.v.every(v=>Math.abs(v)<1e-7))this.material.v[1]=.006;this.fade=0;}}
 step(){if(!this.p.running)return [0,0];const p=this.s,m=this.material;for(const key of ['rate','drive','yield','coupling','recovery','loss','level'])p[key]+=(this.p[key]-p[key])*this.smooth;const total=TAU*p.rate/this.sr,count=Math.max(1,Math.ceil(total/.045)),h=total/count,seconds=1/(this.sr*count);let l=0,r=0;for(let j=0;j<count;j++){m.step(h,seconds,p);l+=(.8*m.v[1]+.4*m.v[3]-.2*m.v[5])/count;r+=(.7*m.v[1]+.35*m.v[4]-.15*m.v[0])/count;}this.hpL=l-this.oldL+this.dc*this.hpL;this.oldL=l;this.hpR=r-this.oldR+this.dc*this.hpR;this.oldR=r;this.fade=Math.min(1,this.fade+1/(.025*this.sr));l=this.hpL*p.level*3*this.fade;r=this.hpR*p.level*3*this.fade;const peak=Math.max(Math.abs(l),Math.abs(r)),gain=peak>.85?.85/peak:1;return [l*gain,r*gain];}
}
for(const sr of [44100,48000,96000]) {
 const r=new Renderer(sr);r.configure({running:true});let sumL=0,sumR=0,power=0;
 for(let i=0;i<8192;i++) {
  if(i===1024)r.configure({coupling:.25,drive:.8,rate:450,recovery:.1,yield:.15});
  if(i===2048)r.quiet();if(i===2300)r.material.strike(r.p.drive,4);if(i===3072)r.reset();if(i===3100)r.material.strike(r.p.drive,0);
  const y=r.step();sumL+=y[0];sumR+=y[1];power+=y[0]*y[0]+y[1]*y[1];
  if([0,15,255,1023,2047,2300,3072,4095,8191].includes(i))console.log([sr,i,...y,sumL,sumR,power,...r.material.x,...r.material.v,...r.material.rest,...r.material.hard].map(x=>Number(x).toPrecision(17)).join(','));
 }
}
