// Runs the real browser build in a disposable profile; never uses user saves.
const {chromium}=require('playwright');
const fs=require('node:fs');
const path=require('node:path');
const {execFileSync}=require('node:child_process');
const assert=require('node:assert/strict');
const url=process.env.MIRROR_BENCH_URL||'https://mirror.prismals.net/';
const output=path.resolve(process.env.MIRROR_BENCH_OUT||'output/browser-benchmark');
const seconds=Number(process.env.MIRROR_BENCH_SECONDS||12);
const scale=Number(process.env.MIRROR_BENCH_SCALE||1);
assert(Number.isFinite(seconds)&&seconds>=3&&seconds<=120,'Phase duration must be 3–120 seconds');
assert(scale===1||scale===2,'Device scale must be 1 or 2');
fs.mkdirSync(output,{recursive:true});
const result={url,started:new Date().toISOString(),conditions:{viewport:[1280,800],deviceScaleFactor:scale,headless:true,phaseSeconds:seconds,repeat:3,profile:'disposable; no prior browser or application saves'},startup:[],phases:[],errors:[]};
const percentile=(values,p)=>{if(!values.length)return null;const s=[...values].sort((a,b)=>a-b);return s[Math.floor((s.length-1)*p)];};
function cadence(times){const gaps=times.slice(1).map((t,i)=>t-times[i]);return {count:times.length,fps:gaps.length&&times.at(-1)>times[0]?gaps.length*1000/(times.at(-1)-times[0]):0,p50Ms:percentile(gaps,.5),p95Ms:percentile(gaps,.95),p99Ms:percentile(gaps,.99),worstMs:gaps.length?Math.max(...gaps):null,over50ms:gaps.filter(x=>x>50).length,over100ms:gaps.filter(x=>x>100).length};}
function checkpoint(){fs.writeFileSync(path.join(output,'results.json'),JSON.stringify(result,null,2)+'\n');}
(async()=>{
 const browser=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:true});
 try{
  const sys=await browser.newBrowserCDPSession();result.browser=await sys.send('Browser.getVersion');result.gpu=(await sys.send('SystemInfo.getInfo')).gpu.devices;
  const context=await browser.newContext({viewport:{width:1280,height:800},deviceScaleFactor:scale});
  await context.addInitScript(()=>{
   const bench=window.__mirrorBench={phase:null,submits:[],samples:[],responses:[],uploads:0,uploadBytes:0,firstFrame:null,click:null,pendingInput:[]};
   let status;
   Object.defineProperty(window,'mirrorStatus',{configurable:true,get(){return status;},set(value){status=value;let frame;Object.defineProperty(value,'frame',{configurable:true,get(){return frame;},set(next){frame=next;const now=performance.now();if(next.workstation&&next.sprites>20&&bench.firstFrame===null)bench.firstFrame=now;if(bench.phase){bench.samples.push(now);for(const input of bench.pendingInput){if(input.sample===null&&next.flight?.workstation?.panels?.[input.index])input.sample=now;} }}});}});
   const submit=GPUQueue.prototype.submit;GPUQueue.prototype.submit=function(...args){const now=performance.now();if(bench.phase){bench.submits.push(now);for(const input of bench.pendingInput)if(input.sample!==null&&input.submit===null)input.submit=now;}return submit.apply(this,args);};
   const write=GPUQueue.prototype.writeBuffer;GPUQueue.prototype.writeBuffer=function(...args){if(bench.phase){bench.uploads++;bench.uploadBytes+=args[2]?.byteLength||0;}return write.apply(this,args);};
   addEventListener('keydown',e=>{const index=['ArrowUp','ArrowDown','ArrowLeft','ArrowRight'].indexOf(e.code);if(index>=0&&bench.phase)bench.pendingInput.push({index,event:performance.now(),sample:null,submit:null});},true);
   addEventListener('click',e=>{if(e.target?.id==='start-button')bench.click=performance.now();},true);
  });
  const page=await context.newPage();const pageCDP=await context.newCDPSession(page);await pageCDP.send('Performance.enable');
  page.on('console',m=>{if(m.type()==='error')result.errors.push(m.text());});page.on('pageerror',e=>result.errors.push(String(e)));
  let network=[];
  context.on('requestfinished',async req=>{try{const res=await req.response();const sizes=await req.sizes();network.push({url:req.url(),status:res?.status(),responseBytes:Math.max(0,sizes.responseBodySize),headersBytes:Math.max(0,sizes.responseHeadersSize)});}catch{}});
  async function memory(){const proc=(await sys.send('SystemInfo.getProcessInfo')).processInfo;let rss=null;try{const ids=proc.map(p=>p.id);rss=execFileSync('/bin/ps',['-o','rss=','-p',ids.join(',')],{encoding:'utf8'}).trim().split(/\s+/).reduce((n,x)=>n+Number(x),0)*1024;}catch{}const metrics=Object.fromEntries((await pageCDP.send('Performance.getMetrics')).metrics.map(m=>[m.name,m.value]));return {processes:proc,rssBytes:rss,mainHeapBytes:metrics.JSHeapUsedSize};}
  async function boot(name,reload=false){network=[];const start=Date.now();if(reload)await page.reload();else await page.goto(url);await page.locator('#start-button').click();await page.waitForFunction(()=>__mirrorBench.firstFrame!==null,{},{timeout:240000});const timing=await page.evaluate(()=>({clickToFirstFrameMs:__mirrorBench.firstFrame-__mirrorBench.click,navigationToFirstFrameMs:__mirrorBench.firstFrame,isolated:crossOriginIsolated,frame:mirrorStatus.frame&&{width:mirrorStatus.frame.width,height:mirrorStatus.frame.height},resourceTimings:performance.getEntriesByType('resource').map(r=>({name:r.name,duration:r.duration,transferSize:r.transferSize,encodedBodySize:r.encodedBodySize}))}));result.startup.push({name,elapsedMs:Date.now()-start,...timing,network:[...network],networkBytes:network.reduce((n,x)=>n+x.responseBytes+x.headersBytes,0)});checkpoint();console.log('STARTUP',name,Math.round(timing.clickToFirstFrameMs)+' ms',network.length+' requests');await page.waitForTimeout(3000);}
  async function phase(name,action){const beforeMemory=await memory();const before=await page.evaluate(name=>{const b=__mirrorBench;b.phase=name;b.submits=[];b.samples=[];b.pendingInput=[];b.uploads=0;b.uploadBytes=0;const c=new Int32Array(mirrorAudio.shared,0,4);return{time:performance.now(),audioFrames:mirrorAudio.stats.frames,underrun:Atomics.load(c,2),rate:mirrorAudio.context.sampleRate,audioState:mirrorAudio.context.state};},name);const actionRun=action?action():Promise.resolve();await Promise.all([page.waitForTimeout(seconds*1000),actionRun]);const raw=await page.evaluate(()=>{const b=__mirrorBench;b.phase=null;const c=new Int32Array(mirrorAudio.shared,0,4);return{time:performance.now(),submits:b.submits,samples:b.samples,inputs:b.pendingInput,uploads:b.uploads,uploadBytes:b.uploadBytes,audioFrames:mirrorAudio.stats.frames,underrun:Atomics.load(c,2),audioPeak:mirrorAudio.stats.peak,queueFrames:(Atomics.load(c,1)-Atomics.load(c,0)+32768)%32768};});assert(raw.submits.length>=2,`${name}: renderer stopped producing frames`);assert.equal(result.errors.length,0,`${name}: browser errors: ${result.errors.join('; ')}`);const afterMemory=await memory();const wall=(raw.time-before.time)/1000;const cpuBefore=beforeMemory.processes.reduce((n,p)=>n+p.cpuTime,0),cpuAfter=afterMemory.processes.reduce((n,p)=>n+p.cpuTime,0);const entry={name,wallSeconds:wall,render:cadence(raw.submits),inputPolling:cadence(raw.samples),audio:{sampleRate:before.rate,state:before.audioState,producedFrames:raw.audioFrames-before.audioFrames,productionRatio:(raw.audioFrames-before.audioFrames)/(wall*before.rate),underrunFrames:raw.underrun-before.underrun,underrunSeconds:(raw.underrun-before.underrun)/before.rate,peak:raw.audioPeak,queuedFrames:raw.queueFrames},uploads:{count:raw.uploads,bytes:raw.uploadBytes},cpu:{coreEquivalents:(cpuAfter-cpuBefore)/wall,processBefore:beforeMemory.processes,processAfter:afterMemory.processes},memory:{rssBefore:beforeMemory.rssBytes,rssAfter:afterMemory.rssBytes,mainHeapAfter:afterMemory.mainHeapBytes},inputLatency:raw.inputs.map(i=>({code:i.index,eventToSampleMs:i.sample===null?null:i.sample-i.event,eventToNextSubmitMs:i.submit===null?null:i.submit-i.event})),raw:{submits:raw.submits,samples:raw.samples}};result.phases.push(entry);checkpoint();console.log('PHASE',name,entry.render.fps.toFixed(1)+' submissions/s',entry.render.p95Ms?.toFixed(1)+' ms p95','empty audio '+entry.audio.underrunSeconds.toFixed(3)+' s');}
  await boot('cold');
  for(let i=1;i<=3;i++)await phase('idle-1280-'+i);
  await phase('panel-input-1280',async()=>{for(let i=0;i<10;i++){await page.keyboard.press('ArrowLeft');await page.waitForTimeout(700);}});
  await page.mouse.move(145,251);await page.mouse.down();await page.waitForTimeout(250);await page.mouse.move(610,400,{steps:18});await page.waitForTimeout(250);await page.mouse.up();await page.waitForTimeout(2000);
  await page.mouse.move(380,350);await page.mouse.down();await page.waitForTimeout(250);await page.mouse.move(880,350,{steps:18});await page.waitForTimeout(250);await page.mouse.up();await page.waitForTimeout(400);await page.keyboard.press('Meta+Shift+KeyM');await page.waitForTimeout(2000);
  await page.mouse.click(450,350);await page.waitForTimeout(100);await page.mouse.click(450,350);await page.waitForTimeout(2000);assert.match(await page.title(),/Piano roll/);
  for(let i=0;i<20;i++){await page.mouse.click(230+(i%10)*95,300+Math.floor(i/10)*160+(i%3)*42);await page.waitForTimeout(120);}
  await page.waitForTimeout(2500);await page.keyboard.press('Space');await page.waitForTimeout(1000);
  result.project=await page.evaluate(async()=>{const {openSaves}=await import(new URL('./Storage.mjs',document.baseURI));const f=(await(await openSaves()).load()).find(x=>x.path==='USER/Workstation/Current.wormwood');const d=JSON.parse(new TextDecoder().decode(f.bytes));return{tracks:Object.keys(d.tracks).length,clips:Object.keys(d.clips).length,notes:Object.values(d.clips).reduce((n,c)=>n+(c.content.Midi?.notes.length||0),0)};});assert(result.project.notes>=10,'Representative piano-roll workload must contain real notes');
  for(let i=1;i<=3;i++)await phase('piano-1280-'+i);
  await page.screenshot({path:path.join(output,'piano-1280.png')});
  await page.setViewportSize({width:1920,height:1080});await page.waitForTimeout(2000);await phase('piano-1920');await page.screenshot({path:path.join(output,'piano-1920.png')});
  await page.setViewportSize({width:1280,height:800});await page.waitForTimeout(1000);
  await boot('warm-reload',true);await phase('restored-1280');
  const restoredProject=await page.evaluate(async()=>{const {openSaves}=await import(new URL('./Storage.mjs',document.baseURI));const f=(await(await openSaves()).load()).find(x=>x.path==='USER/Workstation/Current.wormwood');const d=JSON.parse(new TextDecoder().decode(f.bytes));return{tracks:Object.keys(d.tracks).length,clips:Object.keys(d.clips).length,notes:Object.values(d.clips).reduce((n,c)=>n+(c.content.Midi?.notes.length||0),0)};});assert.deepEqual(restoredProject,result.project,'Project contents must survive reloading');result.restoredProject=restoredProject;
  await page.screenshot({path:path.join(output,'restored.png')});
  result.complete=true;result.finished=new Date().toISOString();checkpoint();
 }finally{checkpoint();await browser.close();}
})().catch(error=>{result.failure=String(error.stack||error);checkpoint();console.error(error);process.exitCode=1;});
