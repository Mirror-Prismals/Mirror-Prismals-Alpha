// Isolated end-to-end WASM -> local proxy -> selected native chain test.
// Default is stock EQ; explicit private fixtures may use selected installed plug-ins.
const {spawn}=require('node:child_process'),fs=require('node:fs'),path=require('node:path'),os=require('node:os'),crypto=require('node:crypto'),assert=require('node:assert/strict');
const http=require('node:http');
const {Readable}=require('node:stream');
const {pathToFileURL}=require('node:url');
const {chromium}=require('../browser/runtime/node_modules/playwright');
const {startSpectroStreamListening}=require('./SpectroStreamListening.cjs');
const {installKeyToAudioProbe,measureKeyToAudio}=require('./KeyToAudioPlayback.cjs');
const root=path.resolve(__dirname,'../..'),wait=ms=>new Promise(r=>setTimeout(r,ms));
function parseOptions(argv){
 const options={project:path.join(root,'output/session-host/remote-plugin-fixture.wormwood'),pluginRoot:null,nativeBinary:path.join(root,'target/debug/wormwood'),port:8771,hostPort:18769,report:'remote-plugin-browser-check.json',queue:false,delay:0,burst:0,seconds:8,relayHelper:null,spectroWorker:null,mixedFixtures:null,nativeTracks:1,quality:'uncompressed',liveMidi:false,singleInstrument:false,latencyTrials:0,deepLookahead:false,listen:false};
 for(let i=0;i<argv.length;i+=2){const key=argv[i],value=argv[i+1];if(!value)throw Error('Missing option value');
  if(key==='--project')options.project=path.resolve(value);else if(key==='--plugin-root')options.pluginRoot=path.resolve(value);
  else if(key==='--native-binary')options.nativeBinary=path.resolve(value);
  else if(key==='--port'||key==='--host-port'){const n=Number(value);if(!Number.isInteger(n)||n<1024||n>65535)throw Error('Invalid test port');options[key==='--port'?'port':'hostPort']=n;}
  else if(key==='--queue'){if(!['0','1'].includes(value))throw Error('Queue must be 0 or 1');options.queue=value==='1';}
  else if(key==='--deep-lookahead'){if(!['0','1'].includes(value))throw Error('Deep lookahead must be 0 or 1');options.deepLookahead=value==='1';}
  else if(key==='--listen'){if(!['0','1'].includes(value))throw Error('Listen must be 0 or 1');options.listen=value==='1';}
  else if(key==='--live-midi'){if(!['0','1'].includes(value))throw Error('Live MIDI must be 0 or 1');options.liveMidi=value==='1';}
  else if(key==='--single-instrument'){if(!['0','1'].includes(value))throw Error('Single instrument must be 0 or 1');options.singleInstrument=value==='1';}
  else if(key==='--latency-trials'){const count=Number(value);if(!Number.isInteger(count)||count<1||count>20)throw Error('Latency trials must be between 1 and 20');options.latencyTrials=count;}
  else if(key==='--delay-ms'){const delay=Number(value);if(!Number.isInteger(delay)||delay<0||delay>250)throw Error('Invalid delay');options.delay=delay;}
  else if(key==='--burst-ms'){const burst=Number(value);if(!Number.isInteger(burst)||burst<0||burst>250)throw Error('Invalid burst delay');options.burst=burst;}
  else if(key==='--mixed-fixtures')options.mixedFixtures=path.resolve(value);
  else if(key==='--seconds'){const seconds=Number(value);if(!Number.isInteger(seconds)||seconds<8||seconds>120)throw Error('Invalid duration');options.seconds=seconds;}
  else if(key==='--relay-helper')options.relayHelper=path.resolve(value);
  else if(key==='--spectro-worker')options.spectroWorker=path.resolve(value);
  else if(key==='--native-tracks'){const count=Number(value);if(!Number.isInteger(count)||count<1||count>4)throw Error('Invalid native track count');options.nativeTracks=count;}
  else if(key==='--quality'){if(!['uncompressed','opus-high','opus-economy'].includes(value))throw Error('Invalid streaming quality');options.quality=value;}
  else if(key==='--report'){if(!/^[a-zA-Z0-9_-]+\.json$/.test(value))throw Error('Use a plain JSON report filename');options.report=value;}
  else throw Error('Unknown option');
 }
 if(options.spectroWorker)options.singleInstrument=true;
 if(options.singleInstrument&&(!options.queue||options.relayHelper||options.mixedFixtures||options.nativeTracks!==1||options.quality!=='uncompressed')){
  throw Error('The single instrument fixture requires one queued synth on the local bridge');
 }
 if(options.latencyTrials&&(!options.singleInstrument||options.delay||options.burst))throw Error('Latency comparison requires the single instrument fixture without simulated network delays');
 if(options.listen&&(!options.queue||(!options.relayHelper&&!options.singleInstrument)))throw Error('Listening mode requires queued encrypted playback or the local instrument fixture');
 if(!argv.some((value,index)=>index%2===0&&value==='--report')){
  if(options.latencyTrials)options.report=options.spectroWorker?'spectrostream-key-to-audio.json':'local-pcm-key-to-audio.json';
  else if(options.listen)options.report='remote-plugin-listening.json';
 }
 if(options.deepLookahead&&!options.queue)throw Error("Deep lookahead requires the queued preview");
 if(options.singleInstrument)options.liveMidi=true;
 if(options.liveMidi&&(!options.queue||(!options.mixedFixtures&&!options.singleInstrument)))throw Error('Live MIDI requires queued playback and native instrument fixtures');
 return options;
}
function pairingToken(log,port){const prefix='http://127.0.0.1:'+port+'/#',at=log.indexOf(prefix);if(at<0)return undefined;const value=log.slice(at+prefix.length,at+prefix.length+48);return /^[a-f0-9]{48}$/.test(value)?value:undefined;}
function assertTransportHealthy(t,label){assert(t&&typeof t==='object',label+': transport diagnostics required');assert.equal(t.playing,true,label+': playback must remain running');assert.equal(t.error,null,label+': engine playback error');assert.equal(t.capture_dropped_frames,0,label+': capture must not drop frames');assert(Number.isSafeInteger(t.underruns)&&t.underruns>=0,label+': underrun counter required');}
async function run(options=parseOptions(process.argv.slice(2))){let host,server,browser,relayServer,relayHelper,spectro;const dir=fs.mkdtempSync(path.join(os.tmpdir(),'mirror-plugin-e2e-'));fs.chmodSync(dir,0o700);try{
 const hash=file=>crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex');
 const versions={
  nativeSha256:hash(options.nativeBinary),
  wasmSha256:hash(path.join(root,'output/browser-game/mirror.wasm')),
  mainSha256:hash(path.join(root,'output/browser-game/Main.mjs')),
  inputSha256:hash(path.join(root,'output/browser-game/Input.mjs')),
  pluginQueueSha256:hash(path.join(root,'output/browser-game/PluginQueue.mjs')),
  ...(options.latencyTrials?{audioWorkletSha256:hash(path.join(root,'output/browser-game/AudioWorklet.mjs')),
   audioHostSha256:hash(path.join(root,'output/browser-game/AudioHost.mjs'))}:{}),
  ...(options.relayHelper?{relayHelperSha256:hash(options.relayHelper)}:{}),
 },date=new Date().toISOString();
 const sourceBytes=fs.readFileSync(options.project),fixture=JSON.parse(sourceBytes);
 function sustain(project){
  project.clips['audio-clip'].loop_range=[0,1];
  project.clips['audio-clip'].content.Audio.duration=options.seconds+30;
  const midi=project.clips['midi-clip'].content.Midi;
  midi.quarters=(options.seconds+30)*2;
  midi.notes[0].length=midi.quarters;
 }
 if(!options.singleInstrument)sustain(fixture);
 else{
  assert.equal(fixture.plugins.length,1,'The single instrument fixture requires exactly one plug-in');
  assert.equal(fixture.plugins[0].instrument,true,'The single instrument fixture requires a desktop synth');
  assert.equal(fixture.plugins[0].track,'midi','The single instrument fixture requires the MIDI track');
  delete fixture.tracks.audio;
  delete fixture.clips['audio-clip'];
  fixture.sources={};
  fixture.tracks.midi.name=fixture.plugins[0].name;
  fixture.track_order=['midi'];
  fixture.clip_order=['midi-clip'];
  fixture.clips['midi-clip'].content.Midi.notes=[];
  fixture.clips['midi-clip'].content.Midi.quarters=1800;
 }
 function addTrack(project,sourceTrack,sourceClip,track,plugin){
  const clip=track+'-clip';
  fixture.tracks[track]={...structuredClone(project.tracks[sourceTrack]),id:track,name:plugin.name};
  fixture.track_order.push(track);
  fixture.clips[clip]={...structuredClone(project.clips[sourceClip]),id:clip,track};
  fixture.clip_order.push(clip);
  fixture.plugins.push({...structuredClone(plugin),id:fixture.plugins.length+1,track});
 }
 if(options.nativeTracks>1){
  assert.equal(fixture.plugins.length,1,'Multi-track check expects the stock fixture');
  for(let index=2;index<=options.nativeTracks;index++){
   addTrack(fixture,'audio','audio-clip','audio-'+index,fixture.plugins[0]);
  }
 }
 if(options.mixedFixtures){
  assert.equal(fixture.plugins.length,1,'Mixed VST3 check expects the stock fixture');
  for(const [name,sourceTrack,track] of [['Spinn','audio','fx-vst'],['SyndtSphere','midi','instrument-vst']]){
   const vendor=JSON.parse(fs.readFileSync(path.join(options.mixedFixtures,name+'.wormwood')));
   sustain(vendor);
   assert.equal(vendor.plugins[0].name,name);
   addTrack(vendor,sourceTrack,sourceTrack+'-clip',track,vendor.plugins[0]);
  }
 }
 const midiTrack=options.singleInstrument?'midi':'instrument-vst',midiClip=options.singleInstrument?'midi-clip':midiTrack+'-clip',midiPitch=48,tapPitch=49; // A and W map to C3 and C#3.
 if(options.liveMidi){
  assert(fixture.clips[midiClip].content.Midi.notes.every(note=>note.pitch!==midiPitch&&note.pitch!==tapPitch),'Live MIDI pitches must differ from fixture notes');
  // Keep the target header visible even when there are more lanes than fit vertically.
  fixture.track_order=[midiTrack,...fixture.track_order.filter(track=>track!==midiTrack)];
 }
 const original=Buffer.from(JSON.stringify(fixture));const project=path.join(dir,'project.wormwood');fs.writeFileSync(project,original,{mode:0o600});
 const hostEnv={...process.env,WORMWOOD_ASSET_ROOT:root,WORMWOOD_OUTPUT_ROOT:dir,WORMWOOD_USER_ROOT:options.pluginRoot||path.join(dir,'user'),WORMWOOD_REMOTE_PORT:String(options.hostPort),WORMWOOD_PLUGIN_BRIDGE:'1'};delete hostEnv.MIRROR_SYNC_RELAY;
 let logs='';host=spawn('/bin/zsh',['-c','ulimit -s 65520; exec "$@"','mirror-plugin-test',options.nativeBinary,'--session-sync-host',project,'--seconds',options.listen?'900':'300'],{cwd:root,env:hostEnv,stdio:['ignore','pipe','pipe']});host.stdout.on('data',b=>logs+=b);host.stderr.on('data',b=>logs+=b);
 let token;for(let i=0;i<100;i++){token=pairingToken(logs,options.hostPort);if(token)break;if(host.exitCode!==null)throw Error('Native host exited before pairing; vendor output suppressed');await wait(100);}assert(token,'Native host did not become ready');
 // A separate loopback proxy port avoids the user's running preview server.
 server=spawn('python3',[path.join(root,'BuildSupport/browser/serve.py')],{cwd:root,env:{...process.env,MIRROR_BROWSER_PORT:String(options.port),MIRROR_LOCAL_HOST_PORT:String(options.hostPort),MIRROR_LOCAL_PLUGIN_BRIDGE:'1'},stdio:'ignore'});
 for(let i=0;i<60;i++){try{if((await fetch('http://127.0.0.1:'+options.port+'/')).ok)break;}catch{}await wait(100);}
 browser=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:!options.listen&&!options.latencyTrials});const page=await browser.newPage({viewport:{width:1280,height:720}});page.setDefaultTimeout(20000);const errors=[];let processed=0,nonzero=0,changed=0,lastReply=null,requests=0,batchedRequests=0,largestBatch=0;const pending=[];
 const trackBlocks=new Map();
 const trackRequests=new Map(),trackCompleted=new Map();
 let encryptedRequestBytes=0,encryptedReplyBytes=0;
 let midiPhase=null,midiHeldBlocks=0,midiReleasedBlocks=0,midiLastHeldEnd=null;
 let midiPressedAt,midiReleasedAt,midiReceivedAt,midiReleaseReceivedAt;
 let tap=null;
 function observe(input,output){
  requests++;
  const inputs=input.blocks||[input],outputs=output.blocks||[output];
  if(input.blocks){batchedRequests++;largestBatch=Math.max(largestBatch,inputs.length);}
  if(output.ok&&inputs.length!==outputs.length)throw Error('Invalid plug-in batch replies');
  const track=inputs[0].track;
  trackRequests.set(track,(trackRequests.get(track)||0)+1);
  for(let index=0;index<outputs.length;index++){
   const reply=outputs[index],block=inputs[index];
   lastReply={ok:reply.ok,error:reply.error,track:block.track,frames:block.audio?.length};
   if(!reply.ok)continue;
   if(midiPhase&&block.track===midiTrack){
    const velocity=block.held?.[midiPitch];
    if(velocity>0){
     midiLastHeldEnd=block.start_frame+block.audio.length;
     if(midiPhase==='hold'){
      midiHeldBlocks++;
      midiReceivedAt??=performance.now();
     }
    }else if(midiPhase==='release'&&velocity===0&&midiLastHeldEnd!==null&&block.start_frame>=midiLastHeldEnd){
     midiReleasedBlocks++;
     midiReleaseReceivedAt??=performance.now();
    }
   }
   if(tap&&block.track===midiTrack&&tap.releaseFrame===null){
    const velocity=block.held?.[tapPitch];
    if(velocity>0){
     tap.startFrame??=block.start_frame;
     tap.firstOnAt??=performance.now();
     tap.heldEndFrame=block.start_frame+block.audio.length;
    }else if(velocity===0&&tap.heldEndFrame!==null&&block.start_frame>=tap.heldEndFrame){
     tap.releaseFrame=block.start_frame;
     tap.firstOffAt=performance.now();
    }
   }
   processed++;
   trackCompleted.set(block.track,(trackCompleted.get(block.track)||0)+1);
   if(reply.audio.some(frame=>frame.some(sample=>Math.abs(sample)>0.0001))){
    nonzero++;
    trackBlocks.set(block.track,(trackBlocks.get(block.track)||0)+1);
   }
   if(reply.audio.some((frame,i)=>Math.abs(frame[0]-block.audio[i][0])>0.0001))changed++;
  }
 }
 page.on('pageerror',error=>errors.push(error.message));
 page.on('response',response=>{
  if(options.spectroWorker||!response.url().endsWith('/host-bridge/plugin-process'))return;
  pending.push((async()=>{try{observe(response.request().postDataJSON(),await response.json());}catch{}})());
 });
 let delayedBlocks=0,activeNative=0,peakNative=0,injectDelay=false,pairing='http://127.0.0.1:18749/#'+token;
 const browserOrigin='http://127.0.0.1:'+options.port;
 if(options.latencyTrials)await installKeyToAudioProbe(page,browserOrigin,
  path.join(root,'output/browser-game/AudioWorklet.mjs'),path.join(root,'output/browser-game/AudioHost.mjs'));
 const timings={injectedDelay:[],nativeHttp:[],helperDecode:[],helperEncode:[]};
 let profileWindow=false;
 await page.addInitScript(()=>{
  globalThis.mirrorTimingSamples={};
  globalThis.mirrorPluginTiming=(stage,ms)=>{
   if(!globalThis.mirrorTimingActive)return;
   (globalThis.mirrorTimingSamples[stage]??=[]).push(ms);
  };
 });
 const summarize=values=>{
  const sorted=[...values].sort((a,b)=>a-b);
  const percentile=p=>sorted[Math.floor((sorted.length-1)*p)];
  return {count:sorted.length,p50Ms:percentile(.5),p95Ms:percentile(.95)};
 };
 const injectedDelay=async()=>{
  if(injectDelay&&(options.delay||options.burst)){
   const index=delayedBlocks++;
   await wait(options.delay+[0,2,4,8,12,20][index%6]+(index%40>=38?options.burst:0));
  }
 };
 const cors={'Access-Control-Allow-Origin':browserOrigin,'Access-Control-Allow-Credentials':'true',
             'Access-Control-Allow-Methods':'GET, POST, DELETE, OPTIONS','Access-Control-Allow-Headers':'Content-Type'};
 let relayOrigin;
 if(options.relayHelper){
  const {syncRelay}=await import(pathToFileURL(path.resolve(root,'../sites/prismals-commerce/src/sync-relay.mjs')));
  let handler;
  relayServer=http.createServer(async(req,res)=>{
   try{
    if(['/plugin-capabilities','/plugin-process','/session','/history'].includes(req.url)){
     // The fixture observes native blocks on loopback, before encryption.
     // The encrypted relay handler below still receives only ciphertext.
     if(req.headers.authorization!=='Bearer '+token){res.writeHead(403);res.end();return;}
     const parts=[];
     let bytes=0;
     for await(const part of req){
      bytes+=part.length;
      if(bytes>256*1024){res.writeHead(413);res.end();return;}
      parts.push(part);
     }
     const body=Buffer.concat(parts);
     const processing=req.url==='/plugin-process';
     if(processing){activeNative++;peakNative=Math.max(peakNative,activeNative);}
     try{
      const measured=processing&&profileWindow;
      const arrived=performance.now();
      if(processing)await injectedDelay();
      const nativeStarted=performance.now();
      const native=await fetch('http://127.0.0.1:'+options.hostPort+req.url,{
       method:req.method,headers:{Authorization:'Bearer '+token,'Content-Type':'application/json'},
       ...(!['GET','HEAD'].includes(req.method)?{body}:{}),
      });
      const result=await native.text();
      if(measured&&native.ok){
       timings.injectedDelay.push(nativeStarted-arrived);
       timings.nativeHttp.push(performance.now()-nativeStarted);
      }
      if(processing&&native.ok)observe(JSON.parse(body),JSON.parse(result));
      res.writeHead(native.status,{'Content-Type':'application/json'});res.end(result);return;
     }finally{
      if(processing)activeNative--;
     }
    }
    const request=new Request(relayOrigin+req.url,{method:req.method,headers:req.headers,
     ...(!['GET','HEAD'].includes(req.method)?{body:Readable.toWeb(req),duplex:'half'}:{})});
    const result=await handler(request,{source:'isolated-browser-test'});
    res.writeHead(result.status,Object.fromEntries(result.headers));res.end(await result.text());
   }catch{res.writeHead(502);res.end('{}');}
  });
  await new Promise(resolve=>relayServer.listen(0,'127.0.0.1',resolve));
  relayOrigin='http://127.0.0.1:'+relayServer.address().port;
  handler=syncRelay({origin:relayOrigin,allowedOrigins:[browserOrigin],enablePluginRelay:true,
   principalFor:async()=>({verified:true,subject:'disposable-test-account'}),
   accessFor:async()=>({remoteSync:true,remotePlugins:true,ownsMirror:true})});
  relayHelper=spawn(options.relayHelper,[],{
   env:{...process.env,MIRROR_RELAY_DEVELOPMENT:'1',WORMWOOD_PLUGIN_RELAY_EXPERIMENT:'1',MIRROR_PLUGIN_TIMING:'1'},
   stdio:['pipe','pipe','pipe'],
  });
  let timingLines='';
  relayHelper.stderr.on('data',bytes=>{
   timingLines+=bytes;
   const lines=timingLines.split('\n');
   timingLines=lines.pop().slice(-512);
   if(!profileWindow)return;
   for(const line of lines){
    const sample=/^Mirror plugin timing (helperDecode|helperEncode) (\S+)$/.exec(line);
    if(sample&&Number.isFinite(Number(sample[2])))timings[sample[1]].push(Number(sample[2]));
   }
  });
  let output='';
  relayHelper.stdout.on('data',bytes=>output+=bytes);
  relayHelper.stdin.end(JSON.stringify({relay:relayOrigin,local:relayOrigin,token})+'\n');
  for(let i=0;i<150&&!output.includes('\n');i++){
   if(relayHelper.exitCode!==null)throw Error('Encrypted helper exited');
   await wait(50);
  }
  pairing=output.trim();
  assert(pairing.startsWith('https://mirror.prismals.net/'),'Encrypted fixture helper ready');
 }
 await page.route('https://api.prismals.net/**',async route=>{
  try{
   const request=route.request(),pathname=new URL(request.url()).pathname;
   if(request.method()==='OPTIONS')return await route.fulfill({status:204,headers:cors});
   if(!relayOrigin||!pathname.startsWith('/api/sync/hosts/')){
    return await route.fulfill({contentType:'application/json',headers:cors,body:'{"account":null}'});
   }
   const body=request.postDataBuffer();
   const source=await fetch(relayOrigin+pathname,{method:request.method(),headers:{
    Origin:browserOrigin,'Content-Type':'application/json',
   },...(!['GET','HEAD'].includes(request.method())?{body}:{} )});
   const reply=await source.text();
   if(pathname.endsWith('/plugin-requests')&&source.ok){
    encryptedRequestBytes+=body?.length||0;
    encryptedReplyBytes+=Buffer.byteLength(reply);
   }
   await route.fulfill({status:source.status,headers:cors,contentType:'application/json',body:reply});
  }catch{
   // A pending relay request can finish after the test browser has closed.
   await route.abort('failed').catch(()=>{});
  }
 });
 if(options.spectroWorker)spectro=await startSpectroStreamListening({
  script:options.spectroWorker,page,browserOrigin,nativeOrigin:'http://127.0.0.1:'+options.hostPort,
  token,track:midiTrack,observe,injectDelay:injectedDelay,
 });
 if((options.delay||options.burst)&&!relayOrigin&&!spectro)await page.route('**/host-bridge/plugin-process',async route=>{
  await injectedDelay();await route.continue().catch(()=>{});
 });
 await page.goto('http://127.0.0.1:'+options.port+'/?audio-diagnostics=1'+(options.queue?'&plugin-queue=1':'')+(options.deepLookahead?'&deep-lookahead=1':''));
 async function connect(){if(!new URL(page.url()).searchParams.has('audio-diagnostics')){const url=new URL(page.url());url.searchParams.set('audio-diagnostics','1');await page.goto(url.href);}const summary=page.getByText('Session sync',{exact:true});if(!await page.locator('.session-sync').evaluate(e=>e.open))await summary.click();await page.getByLabel('Desktop pairing link').fill(pairing);await page.getByRole('button',{name:'Connect',exact:true}).click();}
 await connect();await page.waitForURL(u=>u.searchParams.has('host-session'),{timeout:120000});
 await connect();await page.getByRole('button',{name:'Disconnect',exact:true}).waitFor();
 await page.getByLabel('Plug-in streaming quality').selectOption(options.quality);
 await page.getByRole('checkbox',{name:'Enable desktop plug-ins',exact:true}).check();
 await page.getByText(relayOrigin?'Ready. Encrypted internet plug-in preview connected.':'Ready. Desktop plug-in audio is processed by your local host.',{exact:true}).waitFor();
 await page.getByRole('button',{name:'Start Mirror',exact:true}).click();await page.waitForFunction(()=>globalThis.mirrorStatus?.frame?.sprites>20,{},{timeout:120000});
 await page.locator('.session-sync > summary').click();await page.locator('#game').focus();
 async function press(x,y=130){await page.mouse.move(x,y);await page.mouse.down();await wait(140);await page.mouse.up();await wait(200);}
 async function setPlaying(expected){
  for(let attempt=0;attempt<3;attempt++){
   if(await page.evaluate(value=>mirrorAudio.stats.transport?.playing===value,expected))return;
   await page.locator('#game').focus();await page.mouse.move(500,380);
   await page.keyboard.down('Space');await wait(300);await page.keyboard.up('Space');
   try{await page.waitForFunction(value=>mirrorAudio.stats.transport?.playing===value,expected,{timeout:2500});return;}catch{}
  }
  throw Error('Transport did not '+(expected?'start':'pause')+' during browser regression');
 }
 await press(380);await page.bringToFront();await setPlaying(true);
 injectDelay=true;
 const measure=()=>page.evaluate(()=>{
  const control=new Int32Array(mirrorAudio.shared,0,4);
  const capacity=(mirrorAudio.shared.byteLength-control.byteLength)/(2*Float32Array.BYTES_PER_ELEMENT);
  const occupied=(Atomics.load(control,1)-Atomics.load(control,0)+capacity)%capacity;
  return {frames:mirrorAudio.stats.frames,peak:mirrorAudio.stats.peak,transport:mirrorAudio.stats.transport,
   draws:mirrorStatus.draws,queued:mirrorStatus.pluginQueued||0,delivered:mirrorStatus.pluginDelivered||0,
   audioState:mirrorAudio.context.state,visible:!document.hidden,
   synchronous:mirrorStatus.pluginRequests||0,empty:Atomics.load(control,2)>>>0,occupied,time:performance.now()};
 });
 const audioWindow=(start,end)=>{
  const renderedFrames=end.frames-start.frames;
  const consumedFrames=renderedFrames+start.occupied-end.occupied;
  const emptyFrames=(end.empty-start.empty)>>>0;
  const total=consumedFrames+emptyFrames;
  return {elapsedMs:end.time-start.time,renderedFrames,consumedFrames,emptyFrames,
   emptyPercent:total>0?100*emptyFrames/total:null};
 };
 if(options.listen||options.singleInstrument){
  await page.waitForFunction(()=>mirrorStatus.pluginDelivered>=8);
  if(options.liveMidi){
   await press(1097,670);
   await press(1202,183);
   await press(279,316);
   await page.locator('#game').focus();
  }
  let synthProof=null;
  let keyToAudio=null;
  if(options.singleInstrument){
   if(spectro){
    assert.equal(spectro.stats.error,null);
    assert(spectro.stats.payloadBytes>0,'Compressed demo tokens must reach the browser');
   }
   const before=await measure();
   const idleNonzero=nonzero;
   await page.evaluate(()=>{mirrorAudio.stats.peak=0;});
   midiPhase='hold';
   try{
    await page.keyboard.down('a');
    await page.waitForFunction(()=>mirrorAudio.stats.peak>0.001,undefined,{timeout:7000});
    await wait(1000);
    const held=await measure();
    assertTransportHealthy(held.transport,'Single live synth');
    assert(midiHeldBlocks>1&&nonzero>idleNonzero,'Held KeyA must reach the actual native VST3 synth');
    if(spectro)assert(spectro.stats.decodedPeak>0.001,'SpectroStream must reconstruct audible synth audio');
    midiPhase='release';
    await page.keyboard.up('a');
    for(let i=0;i<100&&!midiReleasedBlocks;i++)await wait(50);
    assert(midiReleasedBlocks>0,'Native instrument must receive the live release');
    midiPhase=null;
    tap={startFrame:null,heldEndFrame:null,releaseFrame:null};
    await page.keyboard.down('w');
    await wait(65);
    await page.keyboard.up('w');
    for(let i=0;i<100&&tap.releaseFrame===null;i++)await wait(50);
    assert(tap.releaseFrame>tap.startFrame,'Quick KeyW tap must reach the native instrument in order');
    if(spectro)assert.equal(spectro.stats.error,null);
    assert.equal(errors.length,0);
    synthProof={heldBlocks:midiHeldBlocks,releasedBlocks:midiReleasedBlocks,shortTapFrames:tap.releaseFrame-tap.startFrame,
     heldOutput:audioWindow(before,held),peak:held.peak,...(spectro?{codec:{...spectro.stats}}:{})};
   }catch(error){
    await page.screenshot({path:path.join(root,'output/session-host',options.report.replace(/\.json$/,'-live-midi.png'))}).catch(()=>{});
    throw error;
   }finally{
    midiPhase=null;
    tap=null;
    await page.keyboard.up('a').catch(()=>{});
    await page.keyboard.up('w').catch(()=>{});
   }
   if(options.latencyTrials){
    keyToAudio=await measureKeyToAudio(page,options.latencyTrials);
    assertTransportHealthy((await measure()).transport,'Key-to-audio latency');
    if(spectro)assert.equal(spectro.stats.error,null);
   }
   console.log(JSON.stringify({...synthProof,...(keyToAudio?{keyToAudio}:{})}));
   if(options.listen)await page.evaluate(({label,plugIn})=>{
    document.title=`Mirror · ${label} Listening Test`;
    const banner=document.createElement('div');
    banner.setAttribute('role','status');
    banner.textContent=`✓ ${label.toUpperCase()} READY   ·   Hold A or tap W to play ${plugIn}   ·   Space to play or pause`;
    Object.assign(banner.style,{position:'fixed',left:'50%',top:'12px',transform:'translateX(-50%)',
     zIndex:'1000',padding:'9px 14px',background:'#122c20',color:'#beffd6',border:'1px solid #4e9171',
     borderRadius:'6px',font:'13px system-ui',whiteSpace:'nowrap',pointerEvents:'none'});
    document.body.append(banner);
   },{label:spectro?'SpectroStream':'Local PCM',plugIn:fixture.plugins[0].name});
  }
  await page.bringToFront();
  if(options.listen)console.log('Listening test ready in the opened Chrome window. Close that window to stop.');
  const windows=[];
  const deadline=performance.now()+14*60*1000;
  let previous=await measure();
  const record=()=>fs.writeFileSync(path.join(root,'output/session-host',options.report),JSON.stringify({
   date,versions,quality:spectro?'spectrostream-4kbps':options.quality,delayMs:options.delay,burstMs:options.burst,
   ...(synthProof?{liveMidi:synthProof,projectSha256:hash(project)}:{}),
   ...(spectro?{spectrostream:{...spectro.stats}}:{}),
   ...(keyToAudio?{keyToAudio}:{}),
   lookaheadFrames:options.deepLookahead?16384:8192,windows,
  },null,2));
  record();
  if(!options.listen)return;
  try {
   while(!page.isClosed()&&performance.now()<deadline){
    await wait(1000);
    if(page.isClosed())break;
    const current=await measure();
    if(previous.transport?.playing&&current.transport?.playing&&
       previous.transport.generation===current.transport.generation){
     windows.push({
      ...audioWindow(previous,current),
      positionFrame:current.transport.position_frame,
      bufferedFrames:current.occupied,
      nativeReplies:current.delivered-previous.delivered,
      draws:current.draws-previous.draws,
      audioState:current.audioState,
      visible:current.visible,
     });
     if(windows.length%5===0)record();
    }
    previous=current;
   }
  }catch(error){
   if(!page.isClosed())throw error;
  }finally{record();}
  return;
 }
 for(let i=0;i<100&&!(processed>=3&&nonzero&&changed);i++)await wait(100);
 await Promise.all(pending);if(processed<3||!nonzero)await page.screenshot({path:path.join(root,'output/session-host',options.report.replace(/\.json$/,'.png'))});if(processed<3||!nonzero)console.log(JSON.stringify({requests,lastReply: lastReply && {ok:lastReply.ok,track:lastReply.track,frames:lastReply.frames},uncaughtErrors:errors.length,frame:await page.evaluate(()=>({frames:mirrorAudio.stats.frames,pluginRequests:mirrorStatus.pluginRequests}))}));assert(processed>=3,'Browser must process actual native blocks');assert(nonzero>0,'Native return must contain tone');assert(changed>0,'Native plug-in must change the browser input');
 // Measure real AudioWorklet starvation after the queue has started playing.
 if(options.queue){
  try{await page.waitForFunction(()=>mirrorStatus.pluginDelivered>=8);}
  catch{throw Error('Queued renderer did not deliver eight blocks after startup');}
 }
 await page.evaluate(()=>{globalThis.mirrorTimingActive=true;});
 profileWindow=true;
 const windowStart=await measure();
 if(options.deepLookahead)assert.equal(windowStart.transport?.browser_lookahead_frames,16384,
  "Deeper horizon must reach the WASM renderer");
 const beforeTracks=new Map(trackBlocks);
 const beforeRequestBytes=encryptedRequestBytes,beforeReplyBytes=encryptedReplyBytes;
 await wait((options.seconds-1)*1000);
 await page.evaluate(()=>{mirrorAudio.stats.peak=0;});
 const lateStart=await measure();const lateNativeStart=processed;await wait(1000);await Promise.all(pending);
 const sustained=await measure(),sustainedNativeBlocks=processed-lateNativeStart;assertTransportHealthy(sustained.transport,'Sustained native playback');assert(sustained.frames>lateStart.frames,'Sustained native output must continue');assert(sustained.peak>0.001,'Sustained playback must still contain audio in the measured window');assert(sustainedNativeBlocks>0,'Native requests must continue in the measured window');
 if(options.queue){
  assert(sustained.delivered>lateStart.delivered,'Playback must consume queued replies');
  assert(batchedRequests>0&&largestBatch>1,'Lookahead must exercise native batch processing');
 }
 profileWindow=false;
 const browserTimings=await page.evaluate(()=>{
  globalThis.mirrorTimingActive=false;
  return globalThis.mirrorTimingSamples;
 });
 const stageTiming=Object.fromEntries(Object.entries({...timings,...browserTimings})
  .map(([stage,samples])=>[stage,summarize(samples)]));
 const windowTracks=Object.fromEntries(fixture.plugins.map(({track})=>[track,(trackBlocks.get(track)||0)-(beforeTracks.get(track)||0)]));
 const windowEncryptedBytes=relayOrigin?{requests:encryptedRequestBytes-beforeRequestBytes,replies:encryptedReplyBytes-beforeReplyBytes}:null;
 if(fixture.plugins.length>1)for(const count of Object.values(windowTracks))assert(count>options.seconds,'Each native track must produce nonzero blocks during the measured window');
 let liveMidi=null;
 if(options.liveMidi){
  const waitForMidi=async(observed,message)=>{
   for(let i=0;i<200&&!observed();i++)await wait(50);
   assert(observed(),message);
  };
  try{
   // At 1280×720 in the default desktop layout: right panel page two,
   // its Keyboard switch, then the first arrangement lane's track handle.
   await press(1097,670);
   await press(1202,183);
   await press(279,316);
   const beforeSelection=await measure();
   await page.waitForFunction(delivered=>mirrorStatus.pluginDelivered>delivered,beforeSelection.delivered);
   const beforeMidi=await measure();
   midiPhase='hold';
   midiPressedAt=performance.now();
   await page.keyboard.down('a');
   await waitForMidi(()=>midiHeldBlocks>0,'Native instrument never received live KeyA');
   const heldStart=await measure(),heldStartBlocks=midiHeldBlocks;
   const heldStartRequests=new Map(trackRequests),heldStartCompleted=new Map(trackCompleted),heldStartNonzero=new Map(trackBlocks);
   await wait(1000);
   const heldEnd=await measure();
   const heldTracks=Object.fromEntries(fixture.plugins.map(({track})=>[track,{
    requests:(trackRequests.get(track)||0)-(heldStartRequests.get(track)||0),
    completedBlocks:(trackCompleted.get(track)||0)-(heldStartCompleted.get(track)||0),
    nonzeroBlocks:(trackBlocks.get(track)||0)-(heldStartNonzero.get(track)||0),
   }]));
   const heldOutput=audioWindow(heldStart,heldEnd);
   assertTransportHealthy(heldEnd.transport,'Live MIDI playback');
   assert(midiHeldBlocks>=heldStartBlocks+3,'Native live MIDI must continue while KeyA is held');
   assert(heldEnd.queued>heldStart.queued&&heldEnd.delivered>heldStart.delivered,'Timeline queue must continue delivering while KeyA is held');
   assert(heldOutput.consumedFrames>0,'AudioWorklet must continue consuming samples during the hold');
   for(const [track,activity] of Object.entries(heldTracks)){
    if(track!==midiTrack)assert(activity.requests>=2&&activity.completedBlocks>=2&&activity.nonzeroBlocks>0,`Timeline track ${track} must continue producing native audio while KeyA is held`);
   }
   midiPhase='release';
   midiReleasedAt=performance.now();
   await page.keyboard.up('a');
   await waitForMidi(()=>midiReleasedBlocks>0,'Native instrument never received release for live KeyA');
   await page.waitForFunction(delivered=>mirrorStatus.pluginDelivered>=delivered+4,heldEnd.delivered);
   const afterRelease=await measure(),handoffOutput=audioWindow(beforeMidi,afterRelease);
   assertTransportHealthy(afterRelease.transport,'Lookahead after live MIDI release');
   assert(afterRelease.queued>heldEnd.queued,'Lookahead must continue after the live note ends');
   assert.equal(afterRelease.synchronous,beforeMidi.synchronous,'Live MIDI must keep the mix on the asynchronous path');
   assert.equal(afterRelease.transport.generation,beforeMidi.transport.generation,'Live MIDI must preserve the transport generation');
   liveMidi={track:midiTrack,pitch:midiPitch,nativeHeldBlocks:midiHeldBlocks,nativeReleasedBlocks:midiReleasedBlocks,
    nativeNoteOnMs:midiReceivedAt-midiPressedAt,nativeNoteOffMs:midiReleaseReceivedAt-midiReleasedAt,
    heldSynchronousRequests:heldEnd.synchronous-heldStart.synchronous,heldQueueSubmissions:heldEnd.queued-heldStart.queued,
    heldQueueDeliveries:heldEnd.delivered-heldStart.delivered,heldTracks,heldOutput,
    resumedQueueDeliveries:afterRelease.delivered-heldEnd.delivered,
    handoffRenderedFrames:handoffOutput.renderedFrames,handoffEmptyFrames:handoffOutput.emptyFrames,
    handoffConsumedFrames:handoffOutput.consumedFrames,handoffEmptyPercent:handoffOutput.emptyPercent};
   // Issue both edges before waiting for the native synth. A delayed held reply
   // must still appear before its release in the observed playback timeline.
   midiPhase=null;
   tap={startFrame:null,heldEndFrame:null,releaseFrame:null};
   const tapDownAt=performance.now();
   await page.keyboard.down('w');
   await wait(55);
   await page.keyboard.up('w');
   const tapUpAt=performance.now();
   await waitForMidi(()=>tap.releaseFrame!==null,'Native instrument never received an ordered short KeyW note and release');
   const afterTap=await measure();
   const tapGateMs=(tap.releaseFrame-tap.startFrame)*1000/afterTap.transport.sample_rate;
   assert(tapGateMs>=35&&tapGateMs<=180,'Short MIDI tap must retain an audible gate');

   assertTransportHealthy(afterTap.transport,'Lookahead after the short MIDI tap');
   assert.equal(afterTap.synchronous,afterRelease.synchronous,'A short MIDI tap must keep the mix on the asynchronous path');
   assert.equal(afterTap.transport.generation,afterRelease.transport.generation,'A short MIDI tap must preserve the transport generation');
   liveMidi.shortTap={pitch:tapPitch,keyDownToKeyUpMs:tapUpAt-tapDownAt,nativeGateMs:tapGateMs,nativeNoteOnMs:tap.firstOnAt-tapDownAt,
    nativeNoteOffMs:tap.firstOffAt-tapUpAt,firstHeldFrame:tap.startFrame,lastHeldEndFrame:tap.heldEndFrame,
    releaseFrame:tap.releaseFrame,nativeNoteOnObservedAfterKeyUp:tap.firstOnAt>=tapUpAt};
  }catch(error){
   if(tap){
    const stats=await measure().catch(()=>null);
    console.error(JSON.stringify({shortTap:{pitch:tapPitch,firstHeldFrame:tap.startFrame,lastHeldEndFrame:tap.heldEndFrame,
     releaseFrame:tap.releaseFrame},queued:stats?.queued,delivered:stats?.delivered,synchronous:stats?.synchronous,
     audioFrames:stats?.frames,emptyFrames:stats?.empty,playing:stats?.transport?.playing,
     transportFrame:stats?.transport?.position_frame,generation:stats?.transport?.generation}));
   }
   await page.screenshot({path:path.join(root,'output/session-host',options.report.replace(/\.json$/,'-live-midi.png'))}).catch(()=>{});
   throw error;
  }finally{
   midiPhase=null;
   tap=null;
   await page.keyboard.up('a').catch(()=>{});
   await page.keyboard.up('w').catch(()=>{});
  }
 }
 let pauseResume=null;
 if(options.queue){
  const before=sustained.transport.generation;
  await page.locator('#game').focus();
  await setPlaying(false);
  injectDelay=false;
  const paused=await measure();
  assert(paused.transport.generation>before,'Pause must invalidate queued playback');
  await setPlaying(true);
  await page.waitForFunction(generation=>mirrorAudio.stats.transport?.playing===true&&mirrorAudio.stats.transport.generation>generation,paused.transport.generation);
  await page.waitForFunction(delivered=>mirrorStatus.pluginDelivered>=delivered+4,paused.delivered);
  pauseResume={before,paused:paused.transport.generation,resumed:(await measure()).transport.generation};
  injectDelay=true;
 }
 const saved=await page.evaluate(async()=>{const {openSaves,sessionStoreName}=await import('./Storage.mjs');const store=await openSaves(sessionStoreName());const file=await store.read('USER/Workstation/Current.wormwood');store.close();return JSON.parse(new TextDecoder().decode(file));});assert.deepEqual(saved.plugins,JSON.parse(original).plugins,'Saved native state must be preserved');
 await page.getByText('Session sync',{exact:true}).click();await page.getByRole('checkbox',{name:'Enable desktop plug-ins',exact:true}).uncheck();const before=await page.evaluate(()=>{mirrorAudio.stats.peak=0;return mirrorAudio.stats.frames;});await wait(700);const after=await page.evaluate(()=>mirrorAudio.stats.frames);assert(after>before,'Local output must continue with remote inserts disabled');assert((await page.evaluate(()=>mirrorAudio.stats.peak))>0.001,'A local track must remain audible without remote inserts');
 const prior=processed;await page.getByRole('checkbox',{name:'Enable desktop plug-ins',exact:true}).check();for(let i=0;i<100&&processed<prior+3;i++)await wait(100);assert(processed>=prior+3,'Reconnection must resume native processing');
 host.kill('SIGTERM');await page.getByText(/Desktop plug-in.*stopped/).waitFor({timeout:12000});const disconnected=await page.evaluate(()=>mirrorAudio.stats.frames);await wait(700);assert((await page.evaluate(()=>mirrorAudio.stats.frames))>disconnected,'Local output must survive host loss');assert.equal(errors.length,0);
 assert.equal(fs.readFileSync(project).equals(original),true);assert.equal(fs.readFileSync(options.project).equals(sourceBytes),true,'Original fixture must remain untouched');
 const report={date,versions,encryptedRelay:!!relayOrigin,quality:options.quality,plugIns:fixture.plugins.map(({name,track,instrument})=>({name,track,instrument:!!instrument})),windowTracks,windowEncryptedBytes,stageTiming,queue:options.queue,lookaheadFrames:options.deepLookahead?16384:8192,delayMs:options.delay,burstMs:options.burst,delayedBlocks,peakNative,requests,batchedRequests,largestBatch,pauseResume,liveMidi,
 queueMeasurement:{submissions:sustained.queued,delivered:sustained.delivered,draws:sustained.draws-lateStart.draws,audioWorkletEmptyFrames:(sustained.empty-lateStart.empty)>>>0},
 scope:'Local loopback, headless Chromium, selected installed native plug-in in a disposable synthetic project; sustained playback, preserved state, disable/reconnect, host loss. No audio-device or WAN measurement.',plugin:fixture.plugins?.[0]?.name||'unknown',wasmToNativePlugin:true,processedBlocks:processed,nonzeroBlocks:nonzero,modifiedBlocks:changed,sustainedPlaybackSeconds:options.seconds,fullWindow:audioWindow(windowStart,sustained),lateWindow:{renderedFrames:sustained.frames-lateStart.frames,nativeBlocks:sustainedNativeBlocks,peak:sustained.peak,playing:sustained.transport.playing,error:sustained.transport.error,captureDroppedFrames:sustained.transport.capture_dropped_frames,transportUnderruns:sustained.transport.underruns},opaquePluginStatePreserved:true,localOutputContinues:true,reconnectResumes:true,hostLossSurvived:true,nativeProjectUnchanged:true,uncaughtErrors:errors.length};fs.writeFileSync(path.join(root,'output/session-host',options.report),JSON.stringify(report,null,2));console.log(JSON.stringify(report));
}finally{await browser?.close();spectro?.close();for(const child of [relayHelper,host,server])if(child&&child.exitCode===null){child.kill('SIGTERM');await Promise.race([new Promise(r=>child.once('exit',r)),wait(2000)]);}if(relayServer){relayServer.closeAllConnections();await new Promise(resolve=>relayServer.close(resolve));}fs.rmSync(dir,{recursive:true,force:true});}}
module.exports={parseOptions,pairingToken,assertTransportHealthy,run};
if(require.main===module)run().catch(e=>{console.error(e.message);process.exitCode=1;});
