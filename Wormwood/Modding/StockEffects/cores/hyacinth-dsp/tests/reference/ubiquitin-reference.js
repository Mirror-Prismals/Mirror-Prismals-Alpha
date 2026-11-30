const fs=require('fs'), DSP=require('./ubiquitin_web_dsp.js');
const binary=fs.readFileSync(__dirname+'/../../src/engines/data/ubiquitin.bin');
const count=binary.readUInt32LE(0),residues=binary.readUInt32LE(4);let at=8;
function read(n,width){const a=[];for(let i=0;i<n;i++){a.push(width===8?binary.readDoubleLE(at):binary.readFloatLE(at));at+=width;}return a;}
const model=new DSP.Model({frequency_thz:read(count,8),dipole:read(count*3,8),ca_positions_nm:read(residues*3,4),ca_modes:read(count*residues*3,4),thermal_coordinates:read(count*2,8)});
function patch(p){return [[64,128,256,512].indexOf(p.modes),p.band==='collective'?1:0,p.mapping==='linear'?1:0,p.low,p.high,p.excitation==='thermal'?1:0,['x','y','z'].indexOf(p.axis),p.level,p.release];}
const all=[];
for(const rate of [44100,48000,96000]){
 const synth=new DSP.Synth(model,rate);const steps=[];
 for(let b=0;b<18;b++){
  const actions=[];
  if(b===0)actions.push({type:'on',note:60,velocity:.8});
  if(b===2)actions.push({type:'params',params:{axis:'z',modes:128,low:80,high:18000}});
  if(b===3)actions.push({type:'params',params:{mapping:'linear',band:'collective',excitation:'thermal',modes:512}});
  if(b===8)for(const note of [48,55,64,67])actions.push({type:'on',note,velocity:.7});
  if(b===10)actions.push({type:'off',note:55});
  if(b===12)actions.push({type:'params',params:{level:.45,release:.06}});
  if(b===14)actions.push({type:'alloff',immediate:false});
  if(b===17)actions.push({type:'alloff',immediate:true});
  for(const a of actions){if(a.type==='on')synth.noteOn(a.note,a.velocity,a.note);else if(a.type==='off')synth.noteOff(a.note);else if(a.type==='params')synth.setParams(a.params);else synth.allNotesOff(a.immediate);}
  const frames=[128,256,511,64][b%4];const l=new Float32Array(frames),r=new Float32Array(frames);synth.renderInto(l,r);const snap=synth.snapshot();
  steps.push({frames,actions,left:Array.from(l),right:Array.from(r),snapshot:snap,patch:patch(snap.params)});
 }
 all.push({rate,steps});
}
const configs=[];
for(const p of [{},{band:'collective',axis:'y',modes:64},{mapping:'linear',excitation:'thermal',modes:512,low:100,high:20000}])for(const note of [36,60,96]){const pars=DSP.validateParams(p),c=DSP.makeConfig(model,pars,note,48000);configs.push({patch:patch(pars),note,ids:Array.from(c.ids),freq:Array.from(c.frequencies),retained:c.retained_power_fraction,coeff:['lr','li','rr','ri','cr','ci'].map(k=>Array.from(c[k]))});}
fs.writeFileSync(process.argv[2],JSON.stringify({configs,scenarios:all}));
