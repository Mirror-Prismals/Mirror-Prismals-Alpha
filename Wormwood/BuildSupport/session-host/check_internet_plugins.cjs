// Browser -> authenticated encrypted relay -> Swift -> real native plug-in.
// Loopback relay evidence only: no claim of WAN timing or full DAW stability.
const {spawn}=require('node:child_process');const fs=require('node:fs'),path=require('node:path'),os=require('node:os'),http=require('node:http'),assert=require('node:assert/strict'),crypto=require('node:crypto');const {Readable}=require('node:stream');const {pathToFileURL}=require('node:url');const {chromium}=require('../browser/runtime/node_modules/playwright');
const root=path.resolve(__dirname,'../..'),wait=ms=>new Promise(r=>setTimeout(r,ms));
(async()=>{const temp=fs.mkdtempSync(path.join(os.tmpdir(),'mirror-internet-plugins-'));fs.chmodSync(temp,0o700);let native,helper,server,browser;try{
 const fixture=path.join(root,'output/session-host/remote-plugin-fixture.wormwood'),bytes=fs.readFileSync(fixture),originalHash=crypto.createHash('sha256').update(bytes).digest('hex'),project=path.join(temp,'test.wormwood');fs.writeFileSync(project,bytes,{mode:0o600});
 const reserve=http.createServer();await new Promise(r=>reserve.listen(0,'127.0.0.1',r));const port=reserve.address().port;await new Promise(r=>reserve.close(r));
 const env={...process.env,WORMWOOD_ASSET_ROOT:root,WORMWOOD_USER_ROOT:path.join(temp,'user'),WORMWOOD_OUTPUT_ROOT:temp,WORMWOOD_REMOTE_PORT:String(port),WORMWOOD_PLUGIN_BRIDGE:'1'};delete env.MIRROR_SYNC_RELAY;
 let logs='';native=spawn('/bin/zsh',['-c','ulimit -s 65520; exec "$@"','mirror-relay-test',path.join(root,'target/debug/wormwood'),'--session-sync-host',project,'--seconds','180'],{cwd:root,env,stdio:['ignore','pipe','pipe']});native.stdout.on('data',b=>logs+=b);native.stderr.on('data',b=>logs+=b);let token;for(let i=0;i<100;i++){token=logs.match(new RegExp('http://127\\.0\\.0\\.1:'+port+'/#([a-f0-9]{48})'))?.[1];if(token)break;if(native.exitCode!==null)throw Error('Native host exited');await wait(100);}assert(token,'Native host ready');
 const {syncRelay}=await import(pathToFileURL(path.resolve(root,'../sites/prismals-commerce/src/sync-relay.mjs')));let handler,origin;
 server=http.createServer(async(req,res)=>{try{res.setHeader('Access-Control-Allow-Origin',origin?.replace('127.0.0.1','localhost')||'null');res.setHeader('Access-Control-Allow-Credentials','true');res.setHeader('Access-Control-Allow-Methods','GET,POST,DELETE,OPTIONS');res.setHeader('Access-Control-Allow-Headers','Content-Type');if(req.method==='OPTIONS'){res.writeHead(204);return res.end();}if(req.url==='/'){res.setHeader('Content-Type','text/html');return res.end('<title>Isolated plug-in transport test</title>');}if(/^\/[A-Za-z]+\.mjs$/.test(req.url)){res.setHeader('Content-Type','text/javascript');return res.end(fs.readFileSync(path.join(root,'Platform/Browser',req.url.slice(1))));}const request=new Request(origin+req.url,{method:req.method,headers:req.headers,...(!['GET','HEAD'].includes(req.method)?{body:Readable.toWeb(req),duplex:'half'}:{})});const result=await handler(request,{source:'isolated-test'});res.writeHead(result.status,Object.fromEntries(result.headers));res.end(await result.text());}catch{res.writeHead(500);res.end('{}');}});await new Promise(r=>server.listen(0,'127.0.0.1',r));origin='http://127.0.0.1:'+server.address().port;handler=syncRelay({origin,allowedOrigins:[origin,origin.replace('127.0.0.1','localhost')],enablePluginRelay:true,principalFor:async()=>({verified:true,subject:'isolated-account'}),accessFor:async()=>({remoteSync:true,remotePlugins:true,ownsMirror:true})});
 const helperPath=process.env.MIRROR_SYNC_HELPER||path.join(temp,'mirror-sync-host');if(!process.env.MIRROR_SYNC_HELPER)require('./build_relay_helper.cjs')(helperPath,path.join(temp,'swift-cache'));
 let pairing='';helper=spawn(helperPath,[],{env:{...process.env,MIRROR_RELAY_DEVELOPMENT:'1',WORMWOOD_PLUGIN_RELAY_EXPERIMENT:'1'},stdio:['pipe','pipe','pipe']});helper.stdout.on('data',b=>pairing+=b);helper.stdin.end(JSON.stringify({relay:origin,local:'http://127.0.0.1:'+port,token})+'\n');for(let i=0;i<200&&!pairing.includes('\n');i++){if(helper.exitCode!==null)throw Error('Relay helper exited');await wait(50);}assert(pairing.startsWith('https://mirror.prismals.net/'),'Helper ready');
 browser=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:true});const page=await browser.newPage();await page.goto(origin.replace('127.0.0.1','localhost')); 
 const batchCheck=process.env.MIRROR_BATCH_CHECK==='1';
 const results=await page.evaluate(async({pairing,origin,batchCheck})=>{
  const {connectRelay}=await import('./SyncRelay.mjs');
  const {createPluginStream}=await import('./PluginStream.mjs');
  const {createRemotePlugin}=await import('./RemotePlugin.mjs');
  let delay=null,requests=0,wireBytes=0;
  const fetcher=async(url,options)=>{
   const processing=String(url).endsWith('/plugin-requests')&&delay!==null;
   const response=await fetch(url,options);
   if(!processing)return response;
   // Deterministic delay on replies keeps the local relay and real DSP in the
   // path. It models a serial client's response time, including jitter spikes.
   const milliseconds=delay(requests++);
   if(milliseconds)await new Promise(resolve=>setTimeout(resolve,milliseconds));
   wireBytes+=options.body.length+(await response.clone().text()).length;
   return response;
  };
  const relay=await connectRelay(pairing,{origin,fetcher});
  const history=await relay.request('history');
  const capability=await relay.request('plugin-capabilities',{});
  if(!capability.enabled||!capability.packed_pcm)throw Error('Expected current plug-in helper');
  const runs=[];
  const modes=[
   {label:'JSON PCM',quality:'uncompressed',packedPcm:false},
   {label:'Packed PCM',quality:'uncompressed',packedPcm:true},
   {label:'Opus High',quality:'opus-high'},
   {label:'Opus Economy',quality:'opus-economy'},
  ];
  if(batchCheck&&capability.stream_batch!==true)throw Error('Helper does not advertise encrypted batches');
  const scenarios=batchCheck?[{jitter:true,frames:1024,group:4}]:
   [{jitter:false,frames:1024},{jitter:true,frames:1024},{jitter:true,frames:2048}];
  for(const {jitter,frames,group=1} of scenarios){
   const selected=frames===2048||batchCheck?modes.filter(mode=>mode.label!=='JSON PCM'):modes;
   for(const {label,quality,packedPcm} of selected){
    if(!capability.stream_qualities?.includes(quality))throw Error('Missing '+quality);
    const rate=48000,count=jitter?245760/frames/group:48,period=frames*group/rate*1000;
    const serial=Date.now()*16+runs.length;
    const stream=createPluginStream({quality,packedPcm,send:(name,p)=>relay.request(name,p)});
    const client=createRemotePlugin({send:stream,sessionId:history.session_id,revision:history.revision,track:'audio',sampleRate:rate,generation:serial});
    requests=0;wireBytes=0;
    delay=jitter?(index=>[18,24,20,23,16,48][index%6]):(()=>0);
    const times=[];
    let peak=0,changed=0,missed=0;
    const start=performance.now();
    for(let block=0;block<count;block++){
     const inputs=Array.from({length:group},(_,part)=>{
      const startFrame=(block*group+part)*frames;
      const audio=Array.from({length:frames},(_,i)=>{
       const v=Math.fround(.15*Math.sin(2*Math.PI*440*(startFrame+i)/rate));
       return [v,v];
      });
      return {audio,held:Array(128).fill(0),startFrame};
     });
     const began=performance.now();
     const answers=group===1?[await client.process(inputs[0])]:await client.processMany(inputs);
     const finished=performance.now();
     times.push(finished-began);
     if(finished-start>120+(block+1)*period)missed++;
     for(let part=0;part<answers.length;part++){
      const answer=answers[part],input=inputs[part].audio;
      for(let i=0;i<answer.audio.length;i++){
       peak=Math.max(peak,Math.abs(answer.audio[i][0]),Math.abs(answer.audio[i][1]));
       if(Math.abs(answer.audio[i][0]-input[i][0])>.0001)changed++;
      }
     }
    }
    delay=null;
    const elapsedMs=performance.now()-start;
    client.close();
    times.sort((a,b)=>a-b);
    runs.push({label,jitter,frames,blocks:count*group,group,requests:count,periodMs:period,wireBytes,peak,changedSamples:changed,
     audioSeconds:count*frames*group/rate,elapsedMs,missedWith120msHeadStart:missed,
     p50Ms:times[Math.floor(times.length*.5)],p95Ms:times[Math.floor(times.length*.95)]});
   }
  }
  relay.close();
  const renewed=await connectRelay(pairing,{origin});
  const after=await renewed.request('plugin-capabilities',{});
  if(!after.enabled)throw Error('Reconnected bridge disabled');
  const newStream=createPluginStream({packedPcm:true,send:(name,p)=>renewed.request(name,p)});
  const fresh=createRemotePlugin({send:newStream,sessionId:history.session_id,revision:history.revision,track:'audio',sampleRate:44100,generation:Date.now()*16+10000});
  const resumed=await fresh.process({audio:Array.from({length:1024},()=>[.1,.1]),held:Array(128).fill(0),startFrame:0});
  if(resumed.audio.length!==1024)throw Error('Reconnect output incomplete');
  fresh.close();renewed.close();
  return runs;
 },{pairing:pairing.trim(),origin,batchCheck});
 for(const run of results){
  assert(run.peak>0.001);assert(run.changedSamples>0);
  assert.equal(run.blocks,run.jitter?245760/run.frames:48);
 }
 if(!batchCheck)for(const jitter of [false,true]){
  assert(results.find(r=>r.jitter===jitter&&r.frames===1024&&r.label==='Packed PCM').wireBytes <
         results.find(r=>r.jitter===jitter&&r.frames===1024&&r.label==='JSON PCM').wireBytes);
 }
 assert.equal(crypto.createHash('sha256').update(fs.readFileSync(fixture)).digest('hex'),originalHash);
 const report={date:new Date().toISOString(),scope:'Chrome through local encrypted relay and native stock EQ with deterministic reply delays. Byte counts include encrypted HTTP bodies and omit headers. Deadlines are modeled without an audio device.',results,reconnectResumes:true,sourceUnchanged:true};
 fs.writeFileSync(path.join(root,'output/session-host',batchCheck?'internet-plugin-batch-check.json':'internet-plugin-codec-check.json'),JSON.stringify(report,null,2));
 console.log(JSON.stringify(report));
}finally{await browser?.close();for(const child of [native,helper])if(child?.exitCode===null){child.kill('SIGTERM');await Promise.race([new Promise(r=>child.once('exit',r)),wait(2000)]);}if(server){server.closeAllConnections();await new Promise(r=>server.close(r));}fs.rmSync(temp,{recursive:true,force:true});}})().catch(e=>{console.error(e.message);process.exitCode=1;});
