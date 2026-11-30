// Real CryptoKit helper + encrypted Node relay, with a local fake DSP endpoint.
// Verifies transport boundaries; this is not native DSP or WAN validation.
const {spawn,execFileSync}=require('node:child_process');const fs=require('node:fs'),path=require('node:path'),os=require('node:os'),http=require('node:http'),assert=require('node:assert/strict'),crypto=require('node:crypto');const {Readable}=require('node:stream');const {pathToFileURL}=require('node:url');
const root=path.resolve(__dirname,'../..');const wait=ms=>new Promise(r=>setTimeout(r,ms));
(async()=>{const temp=fs.mkdtempSync(path.join(os.tmpdir(),'mirror-plugin-relay-'));let relay,local,child,browser;let localCalls=0,encryptedOnly=true;try{
 const helper=process.env.MIRROR_SYNC_HELPER||path.join(temp,'mirror-sync-host');if(!process.env.MIRROR_SYNC_HELPER)require('./build_relay_helper.cjs')(helper,path.join(temp,'cache'));
 const token='a'.repeat(48);local=http.createServer(async(req,res)=>{assert.equal(req.headers.authorization,'Bearer '+token);let text='';for await(const chunk of req)text+=chunk;localCalls++;let value;
  if(req.url==='/plugin-capabilities')value={ok:true,enabled:true,max_frames:2048,held:true};
  else if(req.url==='/plugin-process'){const p=JSON.parse(text);assert.equal(p.held.length,128);value={ok:true,...p,audio:p.audio.map(([l,r])=>[l*2,r*2]),plugin_latency_frames:null};}
  else{res.writeHead(404);return res.end();}res.writeHead(200,{'Content-Type':'application/json'});res.end(JSON.stringify(value));});await new Promise(r=>local.listen(0,'127.0.0.1',r));
 const {syncRelay}=await import(pathToFileURL(path.join(root,'../sites/prismals-commerce/src/sync-relay.mjs')));let origin;const handler=syncRelay({origin:'http://127.0.0.1:8791',allowedOrigins:['http://127.0.0.1:8770'],principalFor:async()=>({verified:true,subject:'test'}),enablePluginRelay:true,accessFor:async()=>({remoteSync:true,ownsMirror:true,remotePlugins:true})});
 relay=http.createServer(async(req,res)=>{const cancelled=new AbortController();res.on('close',()=>{if(!res.writableEnded)cancelled.abort();});try{const request=new Request('http://127.0.0.1:8791'+req.url,{signal:cancelled.signal,method:req.method,headers:req.headers,...(!['GET','HEAD'].includes(req.method)?{body:Readable.toWeb(req),duplex:'half'}:{})});const result=await handler(request,{source:'test'});res.writeHead(result.status,Object.fromEntries(result.headers));res.end(await result.text());}catch{res.writeHead(500);res.end('{}');}});await new Promise(r=>relay.listen(0,'127.0.0.1',r));origin='http://127.0.0.1:'+relay.address().port;
 const {relayCipher,parsePairingLink}=await import(pathToFileURL(path.join(root,'Platform/Browser/SyncRelay.mjs')));
 async function connect(experimental){let output='';child=spawn(helper,[],{env:{...process.env,MIRROR_RELAY_DEVELOPMENT:'1',WORMWOOD_PLUGIN_RELAY_EXPERIMENT:experimental?'1':'0'},stdio:['pipe','pipe','pipe']});child.stdout.on('data',b=>output+=b);child.stdin.end(JSON.stringify({relay:origin,local:'http://127.0.0.1:'+local.address().port,token})+'\n');for(let i=0;i<300&&!output.includes('\n');i++)await wait(50);assert(output.startsWith('https://mirror.prismals.net/'));const pairing=parsePairingLink(output.trim()),cipher=await relayCipher(pairing.key),base=origin+'/api/sync/hosts/'+pairing.host;
  async function api(p,body,method=body?'POST':'GET'){const r=await fetch(base+p,{method,headers:{Origin:'http://127.0.0.1:8770',...(body?{'Content-Type':'application/json'}:{})},body:body?JSON.stringify(body):undefined});assert(r.ok,'relay response '+r.status);return {status:r.status,value:await r.json()};}const claimed=await api('/claim',{claim:pairing.claim});let epoch=claimed.value.pluginEpoch;
  let sequence=0;const rpc=async(operation,body={})=>{const id=crypto.randomBytes(16).toString('hex'),seq=++sequence,packet=await cipher.seal(pairing.host,id,'request',{epoch,sequence:seq,operation,body});encryptedOnly&&=!packet.includes('\"held\"');
   const response=await api('/plugin-requests',{id,epoch,sequence:seq,packet});
   const answer=await cipher.open(pairing.host,id,'response',response.value.packet);return answer;};
  rpc.reconnect=async()=>{const next=await api('/claim',{claim:pairing.claim});assert.notEqual(next.value.pluginEpoch,epoch);epoch=next.value.pluginEpoch;sequence=0;};return rpc;
 }
 async function stop(){if(child&&child.exitCode===null){child.kill('SIGTERM');await new Promise(r=>child.once('exit',r));}child=null;}
 let rpc=await connect(true);let answer=await rpc('plugin-capabilities');assert.equal(answer.value.enabled,true);assert.equal(answer.value.transport,'encrypted-http-stream');
 const held=Array(128).fill(0);held[60]=0.8;
 const times=[];const audio=Array.from({length:1024},(_,i)=>[Math.sin(i*.05)*.1,Math.sin(i*.05)*.1]);
 for(let i=0;i<100;i++){const started=performance.now();answer=await rpc('plugin-process',{audio,held});times.push(performance.now()-started);assert.equal(answer.ok,true);assert.equal(answer.value.audio.length,1024);assert.equal(answer.value.audio[7][0],audio[7][0]*2);}
 await rpc.reconnect();answer=await rpc('plugin-capabilities');assert.equal(answer.value.enabled,true);
 const opus=[];
 const {chromium}=require('../browser/runtime/node_modules/playwright');
 browser=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:true});const page=await browser.newPage();
 const moduleCode=fs.readFileSync(path.join(root,'Platform/Browser/RemoteAudioCodec.mjs'),'utf8');
 await page.route('http://localhost/**',r=>r.fulfill({contentType:r.request().url().endsWith('.mjs')?'text/javascript':'text/html',body:r.request().url().endsWith('.mjs')?moduleCode:'<!doctype html><title>Plug-in stream codec test</title>'}));
 await page.goto('http://localhost/');await page.evaluate(async()=>{window.codec=await import('/codec.mjs');});
 for(const quality of ['opus-high','opus-economy']){
  const audio_stream=await page.evaluate(({audio,quality})=>codec.encodeRemoteAudio(audio,quality),{audio,quality});const durations=[];
  for(let i=0;i<40;i++){const start=performance.now();answer=await rpc('plugin-process',{audio_stream,stream_quality:quality,sample_rate:48000,held});durations.push(performance.now()-start);assert.equal(answer.ok,true);assert.equal(answer.value.audio_stream.frames,1024);assert.equal(answer.value.audio,undefined);}
  const decoded=await page.evaluate(stream=>codec.decodeRemoteAudio(stream),answer.value.audio_stream);assert.equal(decoded.length,audio.length);assert(decoded.flat().every(Number.isFinite));
  let cross=0,leftPower=0,rightPower=0;for(let i=0;i<audio.length;i++){cross+=audio[i][0]*decoded[i][0];leftPower+=audio[i][0]**2;rightPower+=decoded[i][0]**2;}assert(cross/Math.sqrt(leftPower*rightPower)>.9,'Lossy stream keeps the tone aligned');
  durations.sort((a,b)=>a-b);opus.push({quality,blocks:40,responseMs:{p50:durations[20],p95:durations[38],max:durations[39]},requestPacketBytes:audio_stream.packets.reduce((n,p)=>n+Buffer.from(p,'base64').length,0)});
 }
 const before=localCalls;assert.equal((await rpc('arbitrary-command',{})).ok,false);assert.equal(localCalls,before);assert(encryptedOnly);await stop();times.sort((a,b)=>a-b);
 const report={encryptedPluginRoundTrips:100,framesPerBlock:1024,responseMs:{p50:times[50],p95:times[95],max:times[99]},unknownOperationRejected:true,reconnectSequenceResets:true,notNativeDSP:true,notWAN:true,opus};
 if(process.env.MIRROR_PLUGIN_REPORT)fs.writeFileSync(process.env.MIRROR_PLUGIN_REPORT,JSON.stringify(report,null,2));console.log(JSON.stringify(report));
 }finally{await browser?.close();if(child?.exitCode===null)child.kill('SIGTERM');for(const server of[local,relay])if(server){server.closeAllConnections();await new Promise(r=>server.close(r));}fs.rmSync(temp,{recursive:true,force:true});}})().catch(e=>{console.error(e.message);process.exitCode=1;});
