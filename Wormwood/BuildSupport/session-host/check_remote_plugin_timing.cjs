// Bounded, isolated local preview benchmark. No user projects or credentials.
// The measured fetch duration is request -> complete response body in Chromium;
// it is not device, network-only, plug-in-only, or acoustic round-trip latency.
const {spawn}=require('node:child_process');
const fs=require('node:fs'),path=require('node:path'),os=require('node:os'),crypto=require('node:crypto'),assert=require('node:assert/strict');
const {chromium}=require('../browser/runtime/node_modules/playwright');
const root=path.resolve(__dirname,'../..'),wait=ms=>new Promise(r=>setTimeout(r,ms));
const HOST_PORT=18779,WEB_PORT=8773,WINDOW_MS=12000;
function hash(file){return crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');}
function quantile(values,p){if(!values.length)return null;const s=[...values].sort((a,b)=>a-b);return s[Math.ceil(p*(s.length-1))];}
function assertTransportHealthy(snapshot,label){
 const t=snapshot.transport;assert(t&&typeof t==='object',`${label}: engine transport diagnostics required`);
 assert.equal(t.playing,true,`${label}: playback must remain running`);
 assert.equal(t.error,null,`${label}: engine playback error`);
 assert.equal(t.capture_dropped_frames,0,`${label}: capture must not drop frames`);
 assert(Number.isSafeInteger(t.underruns)&&t.underruns>=0,`${label}: transport underrun counter required`);
}
(async()=>{let host,server,browser;const dir=fs.mkdtempSync(path.join(os.tmpdir(),'mirror-plugin-timing-'));fs.chmodSync(dir,0o700);try{
 const fixture=JSON.parse(fs.readFileSync(path.join(root,'output/session-host/remote-plugin-fixture.wormwood')));
 fixture.clips['audio-clip'].loop_range=[0,1];fixture.clips['audio-clip'].content.Audio.duration=120;
 fixture.clips['midi-clip'].content.Midi.quarters=240;fixture.clips['midi-clip'].content.Midi.notes[0].length=240;
 const original=Buffer.from(JSON.stringify(fixture)),project=path.join(dir,'project.wormwood');fs.writeFileSync(project,original);
 const versions={nativeSha256:hash(path.join(root,'target/debug/wormwood')),wasmSha256:hash(path.join(root,'output/browser-game/mirror.wasm')),mainSha256:hash(path.join(root,'output/browser-game/Main.mjs'))};
 const hostEnv={...process.env,WORMWOOD_ASSET_ROOT:root,WORMWOOD_OUTPUT_ROOT:dir,WORMWOOD_USER_ROOT:path.join(dir,'user'),WORMWOOD_REMOTE_PORT:String(HOST_PORT),WORMWOOD_PLUGIN_BRIDGE:'1'};delete hostEnv.MIRROR_SYNC_RELAY;
 let logs='';host=spawn('/bin/zsh',['-c','ulimit -s 65520; exec "$@"','mirror-timing',path.join(root,'target/debug/wormwood'),'--session-sync-host',project,'--seconds','300'],{cwd:root,env:hostEnv,stdio:['ignore','pipe','pipe']});host.stdout.on('data',b=>logs+=b);host.stderr.on('data',b=>logs+=b);
 let token;for(let i=0;i<100;i++){token=logs.match(new RegExp('http://127\\.0\\.0\\.1:'+HOST_PORT+'/#([a-f0-9]{48})'))?.[1];if(token)break;if(host.exitCode!==null)throw Error('Native host exited before pairing');await wait(100);}assert(token,'Native host did not become ready');
 server=spawn('python3',[path.join(root,'BuildSupport/browser/serve.py')],{cwd:root,env:{...process.env,MIRROR_BROWSER_PORT:String(WEB_PORT),MIRROR_LOCAL_HOST_PORT:String(HOST_PORT),MIRROR_LOCAL_PLUGIN_BRIDGE:'1'},stdio:'ignore'});
 let ready=false;for(let i=0;i<60;i++){try{ready=(await fetch('http://127.0.0.1:'+WEB_PORT+'/')).ok;if(ready)break;}catch{}await wait(100);}assert(ready,'Temporary web server not ready');
 browser=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:true});
 const page=await browser.newPage({viewport:{width:1280,height:720},deviceScaleFactor:1});page.setDefaultTimeout(20000);const errors=[];page.on('pageerror',e=>errors.push(e.message));
 await page.route('https://api.prismals.net/**',route=>route.fulfill({contentType:'application/json',headers:{'Access-Control-Allow-Origin':'http://127.0.0.1:'+WEB_PORT,'Access-Control-Allow-Credentials':'true'},body:'{"account":null}'}));
 await page.addInitScript(()=>{
  const originalFetch=window.fetch.bind(window);window.__pluginTiming=[];window.__pluginTimingPending=[];window.__pluginPositive=0;
  window.fetch=async function(input,init){
   const url=typeof input==='string'?input:input?.url||String(input);
   if(!url.endsWith('/host-bridge/plugin-process'))return originalFetch(input,init);
   const start=performance.now();let frames=0;try{frames=JSON.parse(init?.body||'{}').audio?.length||0;}catch{}
   try{const response=await originalFetch(input,init);const pending=response.clone().arrayBuffer().then(bytes=>{const end=performance.now();let ok=false;try{const value=JSON.parse(new TextDecoder().decode(bytes));ok=value.ok===true;if(ok&&value.audio?.some(f=>f.some(v=>Math.abs(v)>0.0001)))window.__pluginPositive++;}catch{}if(window.__pluginTiming.length<10000)window.__pluginTiming.push({start,end,frames,status:response.status,ok});});window.__pluginTimingPending.push(pending);return response;}
   catch(error){window.__pluginTiming.push({start,end:performance.now(),frames,status:0});throw error;}
  };
 });
 await page.goto('http://127.0.0.1:'+WEB_PORT+'/?audio-diagnostics=1');
 async function connect(){if(!new URL(page.url()).searchParams.has('audio-diagnostics')){const url=new URL(page.url());url.searchParams.set('audio-diagnostics','1');await page.goto(url.href);}if(!await page.locator('.session-sync').evaluate(e=>e.open))await page.getByText('Session sync',{exact:true}).click();await page.getByLabel('Desktop pairing link').fill('http://127.0.0.1:18749/#'+token);await page.getByRole('button',{name:'Connect',exact:true}).click();}
 await connect();await page.waitForURL(u=>u.searchParams.has('host-session'),{timeout:30000});
 await connect();await page.getByRole('button',{name:'Disconnect',exact:true}).waitFor();
 const copied=await page.evaluate(async()=>{const {openSaves,sessionStoreName}=await import('./Storage.mjs');const store=await openSaves(sessionStoreName());const file=await store.read('USER/Workstation/Current.wormwood');store.close();const p=JSON.parse(new TextDecoder().decode(file));return {midi:p.clips['midi-clip'],tracks:p.tracks};});
 assert.equal(copied.midi.content.Midi.notes[0].length,240,'Copied MIDI must keep its full measurement duration');
 await page.getByRole('checkbox',{name:'Enable desktop plug-ins',exact:true}).check();await page.getByText('Ready. Desktop plug-in audio is processed by your local host.',{exact:true}).waitFor();
 await page.getByRole('button',{name:'Start Mirror',exact:true}).click();await page.waitForFunction(()=>globalThis.mirrorStatus?.frame?.sprites>20,{},{timeout:120000});
 await page.evaluate(()=>{const a=mirrorAudio,write=a.write.bind(a);a.signal={nonzero:0,zeroRun:0,maxZeroRun:0};a.write=(bytes,frames)=>{const pcm=new Float32Array(bytes.buffer,bytes.byteOffset,frames*2);for(let i=0;i<frames;i++){if(Math.abs(pcm[i])>0.0001||Math.abs(pcm[frames+i])>0.0001){a.signal.nonzero++;a.signal.zeroRun=0;}else{a.signal.zeroRun++;a.signal.maxZeroRun=Math.max(a.signal.maxZeroRun,a.signal.zeroRun);}}return write(bytes,frames);};});
 await page.locator('.session-sync > summary').click();await page.locator('#game').focus();
 await page.mouse.move(380,130);await page.mouse.down();await wait(140);await page.mouse.up();await wait(200);await page.bringToFront();await page.locator('#game').focus();await page.mouse.move(500,380);await page.keyboard.down('Space');await wait(400);await page.keyboard.up('Space');
 async function snapshot(){return page.evaluate(()=>{const c=new Int32Array(mirrorAudio.shared,0,4),r=Atomics.load(c,0),w=Atomics.load(c,1);return {time:performance.now(),produced:mirrorAudio.stats.frames,empty:Atomics.load(c,2)>>>0,queued:(w-r+32768)%32768,draws:mirrorStatus.draws,sampleRate:mirrorAudio.context.sampleRate,contextState:mirrorAudio.context.state,peak:mirrorAudio.stats.peak,nonzero:mirrorAudio.signal.nonzero,maxZeroRun:mirrorAudio.signal.maxZeroRun,transport:mirrorAudio.stats.transport};});}
 await page.waitForFunction(()=>window.__pluginPositive>0,{},{timeout:15000});
 const phases=[];
 for(const enabled of [true,false,true]){
  if(!await page.locator('.session-sync').evaluate(e=>e.open))await page.getByText('Session sync',{exact:true}).click();
  const box=page.getByRole('checkbox',{name:'Enable desktop plug-ins',exact:true});if(enabled)await box.check();else await box.uncheck();
  // Active audio replaces Ready immediately; validate request activity below instead.

  await page.locator('.session-sync > summary').click();await page.locator('#game').focus();await wait(1000);
  await page.evaluate(()=>{mirrorAudio.stats.peak=0;mirrorAudio.signal.maxZeroRun=0;mirrorAudio.signal.zeroRun=0;});const before=await snapshot();assertTransportHealthy(before,'Window start');await wait(WINDOW_MS);const after=await snapshot();
  const requests=await page.evaluate(async({a,b})=>{await Promise.allSettled(__pluginTimingPending);return __pluginTiming.filter(r=>r.start>=a&&r.end<=b);},{a:before.time,b:after.time});
  const durationMs=after.time-before.time,produced=after.produced-before.produced,empty=(after.empty-before.empty)>>>0,consumed=produced+before.queued-after.queued,total=consumed+empty;
  console.error(JSON.stringify({phase:'measurement',enabled,before,after,requestCount:requests.length,okRequests:requests.filter(r=>r.ok).length}));
  assertTransportHealthy(after,'Window end');
  assert.equal(after.transport.capture_dropped_frames,before.transport.capture_dropped_frames,'Capture drops must not grow during measurement');
  const transportUnderrunBlocks=after.transport.underruns-before.transport.underruns;
  assert(transportUnderrunBlocks>=0,'Transport underrun counter must not decrease');
  assert.equal(empty,0,'Browser output queue must not run dry during measurement');
  assert.equal(transportUnderrunBlocks,0,'Engine output must not starve during measurement');
  if(after.peak<=0.001)console.error(JSON.stringify({phase:'invalid-signal',status:await page.locator('.sync-body').textContent(),lastRequests:await page.evaluate(()=>__pluginTiming.slice(-3)),engine:await page.evaluate(()=>({last:mirrorStatus.last,frame:mirrorStatus.frame,logs:mirrorStatus.logs.slice(-2)}))}));
  assert.equal(after.contextState,'running','AudioContext must remain running');assert(after.peak>0.001,'Local instrument must remain audible during measurement');assert(produced>0,'Audio producer must advance');
  if(enabled&&requests.length===0)console.error(JSON.stringify({phase:'invalid',reason:'No native blocks',before,after,status:await page.locator('.sync-body').textContent()}));
  if(enabled)assert(requests.length>0,'Enabled phase must process native blocks');else assert.equal(requests.length,0,'Disabled phase must not send native blocks');
  const durations=requests.map(r=>r.end-r.start),sizes={};for(const r of requests)sizes[r.frames]=(sizes[r.frames]||0)+1;
  phases.push({enabled,durationMs,producedFrames:produced,consumedNonemptyFrames:consumed,emptyFrames:empty,emptyPercent:total?100*empty/total:null,emptyMs:1000*empty/after.sampleRate,transportUnderrunBlocks,captureDroppedFrames:after.transport.capture_dropped_frames-before.transport.capture_dropped_frames,transportStart:before.transport,transportEnd:after.transport,nonzeroRenderedFrames:after.nonzero-before.nonzero,longestRenderedSilenceMs:1000*after.maxZeroRun/after.sampleRate,queueStartFrames:before.queued,queueEndFrames:after.queued,drawSubmissionsPerSecond:1000*(after.draws-before.draws)/durationMs,peak:after.peak,sampleRate:after.sampleRate,requestCount:requests.length,failedRequests:requests.filter(r=>r.status!==200||!r.ok).length,requestBodyCompleteMs:{p50:quantile(durations,.5),p95:quantile(durations,.95),max:durations.length?Math.max(...durations):null},blockFrames:sizes});
 }
 assert.equal(errors.length,0,'No uncaught browser errors');assert.equal(fs.readFileSync(project).equals(original),true,'Source project must remain untouched');
 const report={date:new Date().toISOString(),scope:`Local loopback synthetic stock EQ, debug native host, headless Chrome, one-second stereo tone loop and sustained local MIDI note; two enabled and one disabled ${WINDOW_MS/1000}-second windows after 1-second settling. No physical latency claim.`,measurement:'Fetch start to cloned complete response body receipt; empty frames from AudioWorklet shared counter; transportUnderrunBlocks counts engine output blocks containing starvation separately from those device empty frames. Capture drops are asserted zero. Draw submissions are not display FPS.',hardware:{platform:os.platform(),arch:os.arch(),cpu:os.cpus()[0]?.model,totalMemoryGiB:os.totalmem()/1024**3,node:process.version,browser:browser.version()},versions,viewport:{width:1280,height:720,dpr:1},phases,uncaughtBrowserErrors:errors,sourceProjectUnchanged:true,limitations:['Headless and debug builds may differ from release performance.','Browser/request serialization and response-clone measurement add overhead.','No audio interface, acoustic round-trip, WAN, third-party plug-in, jitter robustness or subjective listening measurement.','Same browser alternates modes; disabled mode silences the native-insert track and retains local MIDI.','Other machine activity and power state are not controlled.','Disabled mode retains an unavailable native insert and its browser boundary; it is not a clean no-plugin DAW baseline.']};
 const out=path.join(root,'output/session-host/remote-plugin-timing.json');fs.writeFileSync(out,JSON.stringify(report,null,2)+'\n');console.log(JSON.stringify({report:out,phases}));
}finally{await browser?.close();for(const child of [host,server])if(child&&child.exitCode===null){child.kill('SIGTERM');await Promise.race([new Promise(r=>child.once('exit',r)),wait(2000)]);}fs.rmSync(dir,{recursive:true,force:true});}})().catch(error=>{console.error(error.message);process.exitCode=1;});
