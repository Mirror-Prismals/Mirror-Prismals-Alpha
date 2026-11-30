/* Ubiquitin modal synthesis in managed JavaScript memory.
 * The model, modal excitation/readout and spectral mappings match protein_core.py.
 * Oscillators use complex recurrence; no frames-by-modes kernels are allocated.
 * This module has no browser, WebAudio, Objective-C or Python dependency.
 */
(function (root, factory) {
  'use strict';
  const api = factory();
  if (typeof module === 'object' && module.exports) module.exports = api;
  if (root) root.ProteinDSP = api;
})(typeof globalThis !== 'undefined' ? globalThis : this, function () {
  'use strict';

  const TAU = 2 * Math.PI;
  const S24 = 8388608;
  const DEFAULTS = Object.freeze({modes:256, band:'all', mapping:'log', low:40,
    high:14000, excitation:'kick', axis:'x', level:0.65, release:0.35});
  const PARAM_KEYS = Object.keys(DEFAULTS);
  const f32 = Math.fround;

  function flatten(value) {
    if (!value || typeof value.length !== 'number') throw new Error('Missing model array.');
    if (value.length && Array.isArray(value[0])) {
      const result = [];
      const visit = function (part) {
        for (let i=0; i<part.length; i++) {
          if (Array.isArray(part[i])) visit(part[i]); else result.push(Number(part[i]));
        }
      };
      visit(value);
      return result;
    }
    return value;
  }

  function checkedArray(value, Type, length, label) {
    const result = new Type(flatten(value));
    if (length !== null && result.length !== length) throw new Error(label + ' dimensions do not match.');
    for (let i=0; i<result.length; i++) {
      if (!Number.isFinite(result[i])) throw new Error(label + ' contains a nonfinite value.');
    }
    return result;
  }

  class Model {
    constructor(data) {
      this.frequency_thz = checkedArray(data.frequency_thz, Float64Array, null, 'Frequencies');
      const count = this.frequency_thz.length;
      if (!count) throw new Error('The model contains no vibration modes.');
      for (let i=0; i<count; i++) {
        if (!(this.frequency_thz[i] > 0)) throw new Error('Vibration frequencies must be positive.');
      }
      this.dipole = checkedArray(data.dipole, Float64Array, count*3, 'Dipole derivatives');
      this.ca_positions_nm = checkedArray(data.ca_positions_nm, Float32Array, null, 'C-alpha positions');
      if (!this.ca_positions_nm.length || this.ca_positions_nm.length % 3) throw new Error('Invalid C-alpha geometry.');
      this.residue_count = this.ca_positions_nm.length / 3;
      this.ca_modes = checkedArray(data.ca_modes, Float32Array,
        count*this.ca_positions_nm.length, 'C-alpha mode vectors');
      this.thermal_coordinates = checkedArray(data.thermal_coordinates, Float64Array,
        count*2, 'Declared thermal initial coordinates');
      this.metadata = Object.assign({}, data.metadata || {});
      this.mode_count = count;
      this.activity = new Float64Array(count);
      let hasActivity = false;
      for (let i=0; i<count; i++) {
        const j=3*i;
        const a=this.dipole[j]**2+this.dipole[j+1]**2+this.dipole[j+2]**2;
        this.activity[i]=a;
        if (a>0) hasActivity=true;
      }
      if (!hasActivity) throw new Error('The model has no dipole-active modes.');
    }
  }

  function finiteNumber(value, fallback) {
    const result=Number(value);
    return Number.isFinite(result) ? result : fallback;
  }

  function validateParams(params) {
    const p=Object.assign({},DEFAULTS,params || {});
    p.modes=Math.max(8,Math.min(512,Math.trunc(finiteNumber(p.modes,256))));
    p.band=p.band==='collective'?'collective':'all';
    p.mapping=p.mapping==='linear'?'linear':'log';
    p.low=Math.max(10,Math.min(18000,finiteNumber(p.low,40)));
    p.high=Math.max(p.low+1,Math.min(22000,finiteNumber(p.high,14000)));
    p.excitation=p.excitation==='thermal'?'thermal':'kick';
    p.axis=['x','y','z'].indexOf(p.axis)>=0?p.axis:'x';
    p.level=Math.max(0,Math.min(1,finiteNumber(p.level,0.65)));
    p.release=Math.max(0.03,Math.min(8,finiteNumber(p.release,0.35)));
    const result={};
    for (const key of PARAM_KEYS) result[key]=p[key];
    return result;
  }

  function makeConfig(model, inputParams, note, rate) {
    const p=validateParams(inputParams);
    const source=model.frequency_thz;
    let lo=Infinity,hi=-Infinity,minIndex=0;
    for (let i=0; i<source.length; i++) {
      if (source[i]<source[minIndex]) minIndex=i;
      if (p.band==='all' || source[i]<=5) {
        lo=Math.min(lo,source[i]); hi=Math.max(hi,source[i]);
      }
    }
    const fallback=!Number.isFinite(lo);
    if (fallback) lo=hi=source[minIndex];
    const transpose=2**((Number(note)-60)/12);
    const mapped=new Float64Array(source.length);
    let candidates=[];
    for (let i=0; i<source.length; i++) {
      let freq=p.low;
      if (hi>lo) {
        if (p.mapping==='log') {
          const fraction=Math.log(source[i]/lo)/Math.log(hi/lo);
          freq=p.low*Math.exp(fraction*Math.log(p.high/p.low));
        } else {
          freq=p.low+(source[i]-lo)/(hi-lo)*(p.high-p.low);
        }
      }
      freq*=transpose;
      mapped[i]=freq;
      const bandAllowed=fallback ? i===minIndex : p.band==='all' || source[i]<=5;
      if (bandAllowed && freq>0 && freq<0.49*rate) candidates.push(i);
    }
    const active=candidates.filter(i=>model.activity[i]>1e-24);
    if (active.length) candidates=active;
    const raw=[];
    const axis='xyz'.indexOf(p.axis);
    const thermalScale=Math.sqrt(0.008314462618*300);
    let allPower=0;
    for (let order=0; order<candidates.length; order++) {
      const id=candidates[order], freq=mapped[id];
      const edge=Math.max(0,Math.min(1,(freq/rate-0.42)/0.07));
      const taper=0.5+0.5*Math.cos(Math.PI*edge);
      const omega=TAU*source[id];
      let cr=0,ci;
      if (p.excitation==='thermal') {
        cr=thermalScale*model.thermal_coordinates[id*2]/omega;
        ci=-thermalScale*model.thermal_coordinates[id*2+1]/omega;
      } else {
        ci=-model.dipole[id*3+axis]/omega;
      }
      const dx=model.dipole[id*3]*taper,dy=model.dipole[id*3+1]*taper;
      const lr=cr*dx,li=ci*dx,rr=cr*dy,ri=ci*dy;
      const power=lr*lr+li*li+rr*rr+ri*ri;
      raw.push({id,order,freq,cr,ci,lr,li,rr,ri,power});
      allPower+=power;
    }
    // NumPy's stable ascending power order is reversed before selection.
    raw.sort((a,b)=>(b.power-a.power)||(b.order-a.order));
    const chosen=raw.slice(0,p.modes).sort((a,b)=>(source[a.id]-source[b.id])||(a.id-b.id));
    let selectedPower=0,peakL=0,peakR=0;
    for (const item of chosen) {
      selectedPower+=item.power;
      peakL+=Math.hypot(item.lr,item.li); peakR+=Math.hypot(item.rr,item.ri);
    }
    const rms=Math.sqrt(selectedPower*0.25);
    const gain=Math.min(0.10/Math.max(rms,1e-20),1/Math.max(peakL,peakR,1e-20));
    const n=chosen.length;
    const config={ids:new Uint32Array(n),frequencies:new Float64Array(n),
      lr:new Float32Array(n),li:new Float32Array(n),rr:new Float32Array(n),ri:new Float32Array(n),
      cr:new Float32Array(n),ci:new Float32Array(n),weights:new Float32Array(n),
      source_range:[lo,hi],retained_power_fraction:selectedPower/Math.max(allPower,1e-30)};
    for (let j=0; j<n; j++) {
      const item=chosen[j];
      config.ids[j]=item.id; config.frequencies[j]=item.freq;
      config.lr[j]=item.lr*gain;config.li[j]=item.li*gain;
      config.rr[j]=item.rr*gain;config.ri[j]=item.ri*gain;
      config.cr[j]=item.cr;config.ci[j]=item.ci;
      config.weights[j]=Math.sqrt(item.power)*gain;
    }
    return config;
  }

  function roundEven(value) {
    const lower=Math.floor(value),fraction=value-lower;
    if (fraction<0.5) return lower;
    if (fraction>0.5) return lower+1;
    return lower%2===0?lower:lower+1;
  }

  function quantize24(value) {
    if (!Number.isFinite(value)) return 0;
    if (value<=-1) return -S24;
    if (value>=1) return S24-1;
    return Math.max(-S24,Math.min(S24-1,roundEven(value*S24)));
  }

  function encodeSampleRGB(value) {
    const u=quantize24(value)+S24;
    return [(u>>>16)&255,(u>>>8)&255,u&255];
  }

  function decodeSampleRGB(rgb) {
    return ((((rgb[0]&255)<<16)|((rgb[1]&255)<<8)|(rgb[2]&255))-S24)/S24;
  }

  function integralRamp(value,T) { return value<T?value*value/(2*T):value-T/2; }
  function scaled(array,scale) {
    const out=new Float32Array(array.length);
    for (let i=0;i<out.length;i++) out[i]=array[i]*scale;
    return out;
  }
  function subset(array,indices,Type) {
    const out=new Type(indices.length);
    for (let i=0;i<indices.length;i++) out[i]=array[indices[i]];
    return out;
  }

  class Voice {
    constructor(model,params,note,velocity,token,rate) {
      this.note=Math.trunc(note);this.token=token;
      this.velocity=Math.max(0,Math.min(1,finiteNumber(velocity,0.8)));
      this.age=0;this.env=0;this.released=false;this.releaseOverride=null;
      this.transitionTime=0.020;this.transitionProgress=this.transitionTime;
      this.pending=null;this.advanceCache=new Map();
      this.configure(model,params,rate,true);
    }

    configure(model,params,rate,initial) {
      if (!initial && this.transitionProgress<this.transitionTime) {
        this.pending={model,params:Object.assign({},params),rate};
        return;
      }
      const c=makeConfig(model,params,this.note,rate);
      this.source_range=c.source_range.slice();
      this.selectedIds=c.ids.slice();this.selectedFrequencies=c.frequencies.slice();
      this.selectedWeights=c.weights.slice();
      this.retained_power_fraction=c.retained_power_fraction;
      const target={lr:scaled(c.lr,this.velocity),li:scaled(c.li,this.velocity),
        rr:scaled(c.rr,this.velocity),ri:scaled(c.ri,this.velocity),
        cr:scaled(c.cr,this.velocity),ci:scaled(c.ci,this.velocity)};
      if (initial) {
        this.ids=c.ids.slice();this.f0=c.frequencies.slice();this.f1=c.frequencies.slice();
        for (const key of ['lr','li','rr','ri','cr','ci']) {
          this[key+'0']=target[key].slice();this[key+'1']=target[key].slice();
        }
        this.pr=new Float64Array(this.ids.length);this.pr.fill(1);
        this.pi=new Float64Array(this.ids.length);
        this.prepareSteps(rate);
        return;
      }
      const alpha=Math.min(1,this.transitionProgress/this.transitionTime);
      const oldIndex=new Map(),newIndex=new Map();
      for (let i=0;i<this.ids.length;i++) oldIndex.set(this.ids[i],i);
      for (let i=0;i<c.ids.length;i++) newIndex.set(c.ids[i],i);
      const union=Array.from(new Set(Array.from(this.ids).concat(Array.from(c.ids)))).sort((a,b)=>a-b);
      const n=union.length;
      const state={ids:Uint32Array.from(union),f0:new Float64Array(n),f1:new Float64Array(n),
        pr:new Float64Array(n),pi:new Float64Array(n)};
      for (const key of ['lr','li','rr','ri','cr','ci']) {
        state[key+'0']=new Float32Array(n);state[key+'1']=new Float32Array(n);
      }
      for (let j=0;j<n;j++) {
        const old=oldIndex.get(union[j]),next=newIndex.get(union[j]);
        if (old!==undefined) {
          state.f0[j]=this.f0[old]+(this.f1[old]-this.f0[old])*alpha;
          state.pr[j]=this.pr[old];state.pi[j]=this.pi[old];
          for (const key of ['lr','li','rr','ri','cr','ci']) {
            state[key+'0'][j]=this[key+'0'][old]+(this[key+'1'][old]-this[key+'0'][old])*alpha;
          }
        } else {
          state.f0[j]=c.frequencies[next];
          const angle=TAU*state.f0[j]*this.age;
          state.pr[j]=Math.cos(angle);state.pi[j]=Math.sin(angle);
        }
        if (next!==undefined) {
          state.f1[j]=c.frequencies[next];
          for (const key of ['lr','li','rr','ri','cr','ci']) state[key+'1'][j]=target[key][next];
        } else state.f1[j]=state.f0[j];
      }
      Object.assign(this,state);
      this.transitionProgress=0;
      this.prepareSteps(rate);
    }

    prepareSteps(rate) {
      this.stepR=new Float64Array(this.ids.length);
      this.stepI=new Float64Array(this.ids.length);
      for (let i=0;i<this.ids.length;i++) {
        const angle=TAU*this.f1[i]/rate;
        this.stepR[i]=Math.cos(angle);this.stepI[i]=Math.sin(angle);
      }
      this.advanceCache.clear();
    }

    settle(rate) {
      const selected=new Set(this.selectedIds),keep=[];
      for (let i=0;i<this.ids.length;i++) if (selected.has(this.ids[i])) keep.push(i);
      this.ids=subset(this.ids,keep,Uint32Array);
      this.f1=subset(this.f1,keep,Float64Array);this.f0=this.f1.slice();
      for (const key of ['lr','li','rr','ri','cr','ci']) {
        this[key+'1']=subset(this[key+'1'],keep,Float32Array);
        this[key+'0']=this[key+'1'].slice();
      }
      this.pr=subset(this.pr,keep,Float64Array);this.pi=subset(this.pi,keep,Float64Array);
      this.transitionProgress=this.transitionTime;
      this.prepareSteps(rate);
    }

    renderAdd(mixL,mixR,power,frames,rate,release,scratch) {
      const outL=scratch.left,outR=scratch.right,envelope=scratch.envelope;
      outL.fill(0,0,frames);outR.fill(0,0,frames);
      const dt=1/rate,duration=frames/rate;
      const transition=this.transitionProgress<this.transitionTime;
      const p=this.transitionProgress,T=this.transitionTime;
      let advance=null;
      if (!transition) {
        advance=this.advanceCache.get(frames);
        if (!advance) {
          advance={r:new Float64Array(this.ids.length),i:new Float64Array(this.ids.length)};
          for (let m=0;m<this.ids.length;m++) {
            const angle=TAU*this.f1[m]*duration;
            advance.r[m]=Math.cos(angle);advance.i[m]=Math.sin(angle);
          }
          this.advanceCache.set(frames,advance);
          if (this.advanceCache.size>3) this.advanceCache.delete(this.advanceCache.keys().next().value);
        }
      }
      const fullRampSteps=transition?Math.min(frames,Math.max(0,Math.floor((T-p)/dt))):0;
      const hasBoundary=transition && fullRampSteps<frames && p+fullRampSteps*dt<T;
      for (let m=0;m<this.ids.length;m++) {
        const startR=this.pr[m],startI=this.pi[m];
        let pr=startR,pi=startI,k=0;
        const lr1=this.lr1[m],li1=this.li1[m],rr1=this.rr1[m],ri1=this.ri1[m];
        if (transition) {
          const df=this.f1[m]-this.f0[m];
          const dlr=lr1-this.lr0[m],dli=li1-this.li0[m];
          const drr=rr1-this.rr0[m],dri=ri1-this.ri0[m];
          const firstAngle=TAU*(this.f0[m]*dt+df*((p*dt+0.5*dt*dt)/T));
          let stepR=Math.cos(firstAngle),stepI=Math.sin(firstAngle);
          const acceleration=TAU*df*dt*dt/T;
          const accR=Math.cos(acceleration),accI=Math.sin(acceleration);
          for (;k<fullRampSteps;k++) {
            const a=(p+k*dt)/T;
            outL[k]+=(this.lr0[m]+dlr*a)*pr-(this.li0[m]+dli*a)*pi;
            outR[k]+=(this.rr0[m]+drr*a)*pr-(this.ri0[m]+dri*a)*pi;
            const nextR=pr*stepR-pi*stepI;
            pi=pr*stepI+pi*stepR;pr=nextR;
            const nextStepR=stepR*accR-stepI*accI;
            stepI=stepR*accI+stepI*accR;stepR=nextStepR;
          }
          if (hasBoundary) {
            const time=p+k*dt,a=Math.min(1,time/T);
            outL[k]+=(this.lr0[m]+dlr*a)*pr-(this.li0[m]+dli*a)*pi;
            outR[k]+=(this.rr0[m]+drr*a)*pr-(this.ri0[m]+dri*a)*pi;
            const angle=TAU*(this.f0[m]*dt+df*(integralRamp(time+dt,T)-integralRamp(time,T)));
            const sr=Math.cos(angle),si=Math.sin(angle),nextR=pr*sr-pi*si;
            pi=pr*si+pi*sr;pr=nextR;k++;
          }
        }
        const sr=this.stepR[m],si=this.stepI[m];
        for (;k<frames;k++) {
          outL[k]+=lr1*pr-li1*pi;outR[k]+=rr1*pr-ri1*pi;
          const nextR=pr*sr-pi*si;
          pi=pr*si+pi*sr;pr=nextR;
        }
        let ar,ai;
        if (transition) {
          const area=integralRamp(p+duration,T)-integralRamp(p,T);
          const angle=TAU*(this.f0[m]*duration+(this.f1[m]-this.f0[m])*area);
          ar=Math.cos(angle);ai=Math.sin(angle);
        } else {ar=advance.r[m];ai=advance.i[m];}
        pr=startR*ar-startI*ai;pi=startR*ai+startI*ar;
        const magnitude=Math.max(Math.hypot(pr,pi),1e-30);
        this.pr[m]=pr/magnitude;this.pi[m]=pi/magnitude;
      }
      const target=this.released?0:1;
      const actualRelease=this.releaseOverride===null?release:this.releaseOverride;
      const tau=this.released?Math.max(0.001,actualRelease/Math.log(1000)):0.006;
      const multiplier=Math.exp(-dt/tau);
      let decay=1;
      for (let k=0;k<frames;k++) {
        const e=target+(this.env-target)*decay;
        envelope[k]=e;
        mixL[k]+=outL[k]*e;mixR[k]+=outR[k]*e;power[k]+=e*e;
        decay*=multiplier;
      }
      this.env=target+(this.env-target)*Math.exp(-duration/tau);
      this.age+=duration;
      if (transition) {
        this.transitionProgress+=duration;
        if (this.transitionProgress>=T) {
          this.settle(rate);
          const pending=this.pending;this.pending=null;
          if (pending) this.configure(pending.model,pending.params,pending.rate,false);
        }
      }
    }
  }

  class Synth {
    constructor(model,sampleRate,params) {
      this.model=model;this.sampleRate=Number(sampleRate);
      if (!Number.isFinite(this.sampleRate) || this.sampleRate<8000 || this.sampleRate>192000) {
        throw new Error('Unsupported audio sample rate.');
      }
      this._params=validateParams(params);this._requested=Object.assign({},this._params);
      this._commands=[];this._paramPending=false;this._nextToken=0;
      this.commandOverflows=0;
      this._voices=new Map();this._tails=[];this._level=this._params.level;
      this._lastConfig=makeConfig(model,this._params,60,this.sampleRate);
      this._capacity=0;this._scratch=null;
      this._wave=new Float32Array(256);this._waveCount=256;
      this._rgb=new Uint8Array(128*3);this._rgbCount=128;
      for (let i=0;i<128;i++) this._rgb[3*i]=128;
      this._peak=0;this._rms=0;this.framesRendered=0;
    }

    noteOn(note,velocity,token) {
      if (token===undefined || token===null) token=++this._nextToken;
      this._pushCommand(['on',token,Math.trunc(finiteNumber(note,60)),finiteNumber(velocity,0.8)]);
      return token;
    }
    noteOff(token) { this._pushCommand(['off',token]); }
    allNotesOff(immediate) { this._pushCommand(['alloff',!!immediate]); }
    setParams(changes) {
      const next=validateParams(Object.assign({},this._requested,changes || {}));
      if (PARAM_KEYS.every(key=>next[key]===this._requested[key])) return;
      this._requested=next;
      if (!this._paramPending) {this._paramPending=true;this._pushCommand(['params']);}
    }

    _pushCommand(command) {
      this._commands.push(command);
      if (this._commands.length<=256) return;
      // A suspended AudioContext may keep receiving control messages while
      // renderInto is not being called. Bound that backlog without losing the
      // final note-offs. Only overload recovery restarts already-held voices.
      const held=new Map();
      for (const [token,voice] of this._voices) {
        if (!voice.released) held.set(token,['on',token,voice.note,voice.velocity]);
      }
      for (const pending of this._commands) {
        if (pending[0]==='on') {
          held.delete(pending[1]);
          if (held.size>=4) held.delete(held.keys().next().value);
          held.set(pending[1],pending);
        } else if (pending[0]==='off') held.delete(pending[1]);
        else if (pending[0]==='alloff') held.clear();
      }
      this._commands=[['alloff',true],['params']];
      this._paramPending=true;
      for (const pending of held.values()) this._commands.push(pending);
      this.commandOverflows++;
    }

    _drain() {
      const commands=this._commands.splice(0,Math.min(this._commands.length,128));
      for (const item of commands) {
        if (item[0]==='on') {
          let old=this._voices.get(item[1]);
          this._voices.delete(item[1]);
          if (!old && this._voices.size>=4) {
            let victim=this._voices.keys().next().value;
            for (const [key,voice] of this._voices) if (voice.released) {victim=key;break;}
            old=this._voices.get(victim);this._voices.delete(victim);
          }
          if (old) {
            old.released=true;old.releaseOverride=0.018;old.pending=null;
            this._tails.push(old);if (this._tails.length>4) this._tails.shift();
          }
          this._voices.set(item[1],new Voice(this.model,this._params,item[2],item[3],item[1],this.sampleRate));
        } else if (item[0]==='off') {
          const voice=this._voices.get(item[1]);if (voice) voice.released=true;
        } else if (item[0]==='alloff') {
          if (item[1]) {this._voices.clear();this._tails=[];}
          else for (const voice of this._voices.values()) voice.released=true;
        } else if (item[0]==='params') {
          const next=Object.assign({},this._requested);this._paramPending=false;
          const changed=PARAM_KEYS.some(key=>key!=='level' && key!=='release' && next[key]!==this._params[key]);
          this._params=next;
          if (changed) {
            for (const voice of this._voices.values()) voice.configure(this.model,next,this.sampleRate,false);
            this._lastConfig=makeConfig(this.model,next,60,this.sampleRate);
          }
        }
      }
    }

    _ensureCapacity(frames) {
      if (frames<=this._capacity) return;
      this._capacity=frames;
      this._mixL=new Float64Array(frames);this._mixR=new Float64Array(frames);
      this._power=new Float64Array(frames);
      this._scratch={left:new Float64Array(frames),right:new Float64Array(frames),envelope:new Float64Array(frames)};
    }

    renderInto(left,right) {
      if (!left || !right || left.length!==right.length) throw new Error('Stereo output buffers must have equal lengths.');
      const frames=left.length;
      if (!frames) return;
      this._drain();this._ensureCapacity(frames);
      const mixL=this._mixL,mixR=this._mixR,power=this._power;
      mixL.fill(0,0,frames);mixR.fill(0,0,frames);power.fill(0,0,frames);
      for (const voice of this._voices.values()) voice.renderAdd(mixL,mixR,power,frames,this.sampleRate,this._params.release,this._scratch);
      for (const voice of this._tails) voice.renderAdd(mixL,mixR,power,frames,this.sampleRate,this._params.release,this._scratch);
      const target=this._params.level,multiplier=Math.exp(-1/this.sampleRate/0.015);
      let decay=1,peak=0,squareSum=0;
      for (let k=0;k<frames;k++) {
        const level=target+(this._level-target)*decay;
        const gain=level/Math.sqrt(Math.max(1,power[k]));
        // Quantization genuinely passes through offset-binary R,G,B bytes.
        // Reconstructing those bytes is the value sent to WebAudio.
        let unsigned=quantize24(mixL[k]*gain)+S24;
        let r=(unsigned>>>16)&255,g=(unsigned>>>8)&255,b=unsigned&255;
        const l=(((r<<16)|(g<<8)|b)-S24)/S24;
        unsigned=quantize24(mixR[k]*gain)+S24;
        r=(unsigned>>>16)&255;g=(unsigned>>>8)&255;b=unsigned&255;
        const rr=(((r<<16)|(g<<8)|b)-S24)/S24;
        left[k]=l;right[k]=rr;
        peak=Math.max(peak,Math.abs(l),Math.abs(rr));squareSum+=l*l+rr*rr;
        decay*=multiplier;
      }
      this._level=target+(this._level-target)*Math.exp(-frames/this.sampleRate/0.015);
      for (const [key,voice] of this._voices) if (voice.released && voice.env<1e-5) this._voices.delete(key);
      this._tails=this._tails.filter(voice=>voice.env>=1e-5);
      this._waveCount=Math.min(256,frames);this._rgbCount=Math.min(128,frames);
      for (let k=0;k<this._waveCount;k++) {
        const index=this._waveCount===1?0:Math.floor(k*(frames-1)/(this._waveCount-1));
        this._wave[k]=left[index];
      }
      for (let k=0;k<this._rgbCount;k++) {
        const index=this._rgbCount===1?0:Math.floor(k*(frames-1)/(this._rgbCount-1));
        const u=Math.round(left[index]*S24)+S24;
        this._rgb[3*k]=(u>>>16)&255;this._rgb[3*k+1]=(u>>>8)&255;this._rgb[3*k+2]=u&255;
      }
      this._peak=peak;this._rms=Math.sqrt(squareSum/(2*frames));
      this.framesRendered+=frames;
    }

    snapshot() {
      const voices=Array.from(this._voices.values()),held=voices.filter(v=>!v.released);
      const representative=held.length?held[held.length-1]:voices.length?voices[voices.length-1]:null;
      const displacement=new Float64Array(this.model.ca_positions_nm.length);
      let count,sourceRange,frequencies,weights,retained;
      if (representative) {
        const v=representative,alpha=Math.min(1,v.transitionProgress/v.transitionTime);
        const coordinates=this.model.ca_positions_nm.length;
        for (let m=0;m<v.ids.length;m++) {
          const cr=v.cr0[m]+(v.cr1[m]-v.cr0[m])*alpha;
          const ci=v.ci0[m]+(v.ci1[m]-v.ci0[m])*alpha;
          const q=f32(f32(cr*v.pr[m]-ci*v.pi[m])*v.env);
          const offset=v.ids[m]*coordinates;
          for (let k=0;k<coordinates;k++) displacement[k]+=q*this.model.ca_modes[offset+k];
        }
        count=v.selectedIds.length;sourceRange=v.source_range;
        frequencies=v.selectedFrequencies;weights=v.selectedWeights;retained=v.retained_power_fraction;
      } else {
        const c=this._lastConfig;count=c.ids.length;sourceRange=c.source_range;
        frequencies=c.frequencies;weights=c.weights;retained=c.retained_power_fraction;
      }
      return {wave:Array.from(this._wave.subarray(0,this._waveCount)),
        rgb:Array.from(this._rgb.subarray(0,this._rgbCount*3)),
        ca_displacement:Array.from(displacement,value=>f32(value)),
        active_notes:held.map(v=>v.note),mode_count:count,source_range:sourceRange.slice(),
        mapped_frequencies:Array.from(frequencies),mode_weights:Array.from(weights),
        retained_power_fraction:retained,peak:this._peak,rms:this._rms,
        params:Object.assign({},this._params),sample_rate:this.sampleRate};
    }
  }

  return {Model,Synth,defaults:DEFAULTS,makeConfig,validateParams,quantize24,
    encodeSampleRGB,decodeSampleRGB};
});
