// Test-only timing at the actual Web Audio consumer. Keep the production
// worklet and the browser host code unchanged.
const fs=require('node:fs');
const threshold=0.001;
const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms));

function instrumentWorklet(source){
 const tail='  Atomics.store(this.control,0,r);return true;';
 if(source.split(tail).length!==2)throw Error('AudioWorklet consumer layout changed');
 return source.replace(tail,`  if(!this.keyTimingProbe){
   this.keyTimingProbe=true;
   Atomics.compareExchange(this.control,3,0,1);
  }
  const probe=Atomics.load(this.control,3);
  if(probe===-1){
   for(let i=0;i<left.length;i++){
    if(Math.max(Math.abs(left[i]),Math.abs(right[i]))<${threshold})continue;
    Atomics.compareExchange(this.control,3,-1,-(currentFrame+i+2));break;
   }
  }else if(probe>=0){
   for(let i=left.length-1;i>=0;i--){
    if(Math.max(Math.abs(left[i]),Math.abs(right[i]))<${threshold})continue;
    Atomics.compareExchange(this.control,3,probe,currentFrame+i+1);break;
   }
  }
${tail}`);
}

async function installKeyToAudioProbe(page,origin,worklet,host){
 const source=instrumentWorklet(fs.readFileSync(worklet,'utf8'));
 const hostSource=fs.readFileSync(host,'utf8');
 const original=" await context.audioWorklet.addModule(new URL('./AudioWorklet.mjs',import.meta.url));";
 if(hostSource.split(original).length!==2)throw Error('AudioHost worklet loader changed');
 // Route the page's AudioHost import. A worklet's separate module fetch is
 // outside Playwright's page route on some Chromium configurations.
 const testHost=hostSource.replace(original,` const probeURL=URL.createObjectURL(new Blob([${JSON.stringify(source)}],{type:'text/javascript'}));
 try{await context.audioWorklet.addModule(probeURL);}finally{URL.revokeObjectURL(probeURL);}`);
 await page.route(origin+'/AudioHost.mjs',route=>route.fulfill({contentType:'text/javascript',body:testHost}));
 await page.addInitScript(()=>{
  window.addEventListener('keydown',event=>{
   const probe=window.mirrorKeyToAudioTrial;
   if(!probe||!probe.waiting||event.repeat||event.code!=='KeyA'||event.target.id!=='game')return;
   probe.waiting=false;
   probe.eventTime=event.timeStamp;
   const shared=mirrorAudio.shared;
   const control=new Int32Array(shared,0,4);
   const capacity=(shared.byteLength-control.byteLength)/8;
   probe.bufferedFrames=(Atomics.load(control,1)-Atomics.load(control,0)+capacity)%capacity;
   probe.emptyFrames=Atomics.load(control,2);
   mirrorAudio.stats.peak=0;
   Atomics.store(control,3,-1);
  },{capture:true});
 });
}

function summarizeTrials(trials){
 const sorted=trials.map(trial=>trial.keyToOutputMs).sort((a,b)=>a-b);
 const midpoint=Math.floor(sorted.length/2);
 return {count:sorted.length,minMs:sorted[0],
  medianMs:sorted.length%2?sorted[midpoint]:(sorted[midpoint-1]+sorted[midpoint])/2,
  maxMs:sorted.at(-1)};
}

async function measureKeyToAudio(page,count){
 try{
  await page.waitForFunction(()=>Atomics.load(new Int32Array(mirrorAudio.shared,0,4),3)>0,undefined,{timeout:3000});
 }catch{throw Error('Instrumented audio worklet did not activate');}
 const trials=[];
 for(let i=0;i<count;i++){
  // Wait for the previous note's release and for the consumer to go quiet.
  // Vary the inter-key delay so the trials span the plug-in block phase.
  await wait(800+(i*73)%137);
  let phase='waiting for audio to go quiet';
  try{
   await page.waitForFunction(()=>{
    const {context,shared}=mirrorAudio;
    const last=Atomics.load(new Int32Array(shared,0,4),3);
    return !document.hidden&&context.state==='running'&&last>=0&&
     context.currentTime-Math.max(0,last-1)/context.sampleRate>=0.25;
   },undefined,{timeout:7000});
   await page.evaluate(()=>{window.mirrorKeyToAudioTrial={waiting:true,eventTime:null};});
   phase='waiting for KeyA at the audio output';
   await page.keyboard.down('a');
   const value=await page.waitForFunction(()=>{
    const probe=window.mirrorKeyToAudioTrial;
    const eventTime=probe?.eventTime;
    const {context,shared}=mirrorAudio;
    const control=new Int32Array(shared,0,4);
    const latched=Atomics.load(control,3);
    if(!Number.isFinite(eventTime)||latched>-2)return null;
    const frame=-latched-2;
    const contextTime=frame/context.sampleRate;
    const output=context.getOutputTimestamp();
    if(!output.performanceTime||output.contextTime<contextTime)return null;
    return {keyToOutputMs:output.performanceTime+1000*(contextTime-output.contextTime)-eventTime,
     sampleRate:context.sampleRate,audioFrame:frame,bufferedFramesAtKeyDown:probe.bufferedFrames,
     emptyFramesThroughOutputAnchor:(Atomics.load(control,2)-probe.emptyFrames)>>>0,baseLatencyMs:context.baseLatency*1000,
     outputLatencyMs:context.outputLatency*1000};
   },undefined,{timeout:7000});
   const trial=await value.jsonValue();
   await value.dispose();
   if(!Number.isFinite(trial.keyToOutputMs)||trial.keyToOutputMs<0)throw Error('Invalid browser audio output timestamp');
   trials.push(trial);
  }catch(error){
   const status=await page.evaluate(()=>{
    const {context,shared}=mirrorAudio;
    return {probe:window.mirrorKeyToAudioTrial,frame:Atomics.load(new Int32Array(shared,0,4),3),
     visible:!document.hidden,focused:document.activeElement?.id,state:context.state,currentTime:context.currentTime,
     outputTimestamp:context.getOutputTimestamp(),transportPlaying:mirrorAudio.stats.transport?.playing,
     producedPeak:mirrorAudio.stats.peak};
   }).catch(()=>null);
   throw Error(`Latency trial ${i+1} failed while ${phase}. ${error.message} ${JSON.stringify(status)}`);
  }finally{
   await page.keyboard.up('a').catch(()=>{});
   await page.evaluate(()=>{
    Atomics.store(new Int32Array(mirrorAudio.shared,0,4),3,0);
    delete window.mirrorKeyToAudioTrial;
   }).catch(()=>{});
  }
 }
 return {clock:'Web Audio output timestamp estimate',threshold,summary:summarizeTrials(trials),trials};
}

module.exports={instrumentWorklet,installKeyToAudioProbe,measureKeyToAudio,summarizeTrials};
