// Playwright-only bridge for a single 48 kHz desktop synth. The ordinary
// browser build and desktop host never load the MLX test dependencies.
const {spawn}=require('node:child_process');
const {createInterface}=require('node:readline');
const path=require('node:path');

const codecFrames=1920;
const tokenBytes=20;
const timeoutMs=5000;

async function startCodec(script) {
 const python=path.join(path.dirname(script),'venv','bin','python');
 const child=spawn(python,['-u',script],{stdio:['pipe','pipe','pipe']});
 const lines=createInterface({input:child.stdout});
 let diagnostics='',next=0,pending=null,stopped=false;
 child.stderr.on('data',chunk=>{diagnostics=(diagnostics+chunk).slice(-1600);});
 const ready=new Promise((resolve,reject)=>{pending={resolve,reject};});
 function fail(error) {
  stopped=true;
  pending?.reject(error);
  pending=null;
 }
 child.once('error',fail);
 child.stdin.on('error',fail);
 child.once('exit',()=>fail(Error('SpectroStream worker exited. '+diagnostics.trim())));
 lines.on('line',line=>{
  if(!pending)return;
  const request=pending;
  pending=null;
  try {
   const response=JSON.parse(line);
   if(response.ready===true&&request.id===undefined&&response.depth===16&&response.clockFrames===codecFrames) {
    request.resolve(response);
    return;
   }
   if(response.id!==request.id||response.ok!==true)throw Error(response.error||'Invalid codec worker reply');
   request.resolve(response);
  } catch(error) {request.reject(error);}
 });
 function close() {
  fail(Error('SpectroStream worker closed'));
  lines.close();
  child.kill();
 }
 async function timed(promise,ms) {
  let timer;
  try {return await Promise.race([promise,new Promise((_,reject)=>{
   timer=setTimeout(()=>reject(Error('SpectroStream worker did not reply in time')),ms);
  })]);} finally {clearTimeout(timer);}
 }
 try {await timed(ready,60000);} catch(error) {close();throw error;}
 return {close,async call(op,data={}) {
  if(stopped||pending)throw Error('SpectroStream worker unavailable');
  const id=++next;
  const response=new Promise((resolve,reject)=>{pending={id,resolve,reject};});
  child.stdin.write(JSON.stringify({id,op,...data})+'\n');
  try {return await timed(response,timeoutMs);} catch(error) {close();throw error;}
 }};
}

function expandInput(input,track) {
 const blocks=input.blocks??[input];
 if(!Array.isArray(blocks)||blocks.length<1||blocks.length>4)throw Error('Invalid synth block group');
 let frames=0;
 const expanded=blocks.map(block=>{
  const {spectro_frames,...clock}=block;
  if(clock.audio!==undefined||clock.track!==track||clock.sample_rate!==48000||
     !Number.isInteger(spectro_frames)||spectro_frames<1||spectro_frames>2048)throw Error('Invalid synth block');
  frames+=spectro_frames;
  return {...clock,audio:Array(spectro_frames).fill([0,0])};
 });
 if(frames>4096)throw Error('Synth block group exceeds the desktop limit');
 return {expanded,frames,body:input.blocks?{...input,blocks:expanded}:expanded[0]};
}

function packReplies(native,expanded,frames) {
 const source=native.blocks??[native];
 if(!Array.isArray(source)||source.length!==expanded.length)throw Error('Invalid desktop synth reply');
 const pcm=Buffer.alloc(frames*8);
 let offset=0;
 const headers=source.map((reply,index)=>{
  const {audio,...header}=reply;
  const request=expanded[index];
  if(!header.ok||header.track!==request.track||header.sequence!==request.sequence||
     header.generation!==request.generation||header.sample_rate!==request.sample_rate||
     !Array.isArray(audio)||audio.length!==request.audio.length)throw Error('Invalid desktop synth block');
  for(const frame of audio) {
   if(!Array.isArray(frame)||frame.length!==2||!frame.every(Number.isFinite))throw Error('Invalid desktop stereo audio');
   pcm.writeFloatLE(frame[0],offset);
   pcm.writeFloatLE(frame[1],offset+4);
   offset+=8;
  }
  return header;
 });
 return {pcm,headers};
}

async function startSpectroStreamListening({script,page,browserOrigin,nativeOrigin,token,track,observe,injectDelay}) {
 const codec=await startCodec(script);
 const stats={generation:null,requests:0,tokenFrames:0,payloadBytes:0,requestBytes:0,replyBytes:0,decodedFrames:0,decodedPeak:0,error:null};
 let expected=null;
 const json=(route,body,status=200)=>route.fulfill({status,contentType:'application/json',body:JSON.stringify(body)});
 function readRequest(route,max) {
  const request=route.request();
  const raw=request.postDataBuffer();
  if(request.method()!=='POST'||!raw||raw.length>max)throw Error('Invalid SpectroStream test request');
  return {input:JSON.parse(raw),size:raw.length};
 }
 try {
  await page.route(browserOrigin+'/PluginStream.mjs',route=>route.fulfill({
   contentType:'text/javascript',path:path.join(__dirname,'SpectroStreamListeningClient.mjs'),
  }));
  await page.route(browserOrigin+'/host-bridge/plugin-process',async route=>{
   try {
    if(route.request().headers().authorization!=='Bearer '+token)return await json(route,{ok:false},403);
    const {input,size}=readRequest(route,64*1024);
    const {expanded,frames,body}=expandInput(input,track);
    const {generation,sequence}=expanded[0];
    if(expected)throw Error('Previous SpectroStream tokens are awaiting decode');
    if(stats.generation!==generation){
     await codec.call('reset');
     stats.generation=generation;
    }
    await injectDelay();
    const response=await fetch(nativeOrigin+'/plugin-process',{
     method:'POST',headers:{Authorization:'Bearer '+token,'Content-Type':'application/json'},
     body:JSON.stringify(body),signal:AbortSignal.timeout(timeoutMs),
    });
    const native=await response.json();
    if(!response.ok||!native.ok)return await json(route,{ok:false,error:native.error||'Desktop synth process failed'});
    observe(body,native);
    const {pcm,headers}=packReplies(native,expanded,frames);
    const encoded=await codec.call('encode',{pcm:pcm.toString('base64')});
    if(!Array.isArray(encoded.frames)||encoded.frames.length>3||
       encoded.frames.some(frame=>typeof frame!=='string'||Buffer.from(frame,'base64').length!==tokenBytes))throw Error('Invalid SpectroStream token frame');
    const stream={frames:encoded.frames,generation,sequence,pcmFrames:frames};
    const reply=JSON.stringify({...(input.blocks?{ok:true,blocks:headers}:headers[0]),spectrostream:stream});
    if(stream.frames.length)expected=stream;
    stats.requests++;
    stats.requestBytes+=size;
    stats.replyBytes+=Buffer.byteLength(reply);
    stats.tokenFrames+=stream.frames.length;
    stats.payloadBytes+=stream.frames.length*tokenBytes;
    await route.fulfill({status:200,contentType:'application/json',body:reply});
   } catch(error) {
    stats.error=error.message;
    await json(route,{ok:false,error:'SpectroStream test failed. '+error.message}).catch(()=>{});
   }
  });
  await page.route(browserOrigin+'/spectrostream-test/decode',async route=>{
   try {
    const {input}=readRequest(route,2048);
    if(!expected||input.generation!==expected.generation||input.sequence!==expected.sequence||
       input.pcmFrames!==expected.pcmFrames||!Array.isArray(input.frames)||
       input.frames.length!==expected.frames.length||
       input.frames.some((frame,index)=>frame!==expected.frames[index]))throw Error('Unexpected SpectroStream return');
    const reply=await codec.call('decode',{frames:input.frames});
    const pcm=Buffer.from(reply.pcm,'base64');
    if(reply.frames!==input.frames.length*codecFrames||pcm.length!==reply.frames*8)throw Error('Invalid decoded audio');
    expected=null;
    stats.decodedFrames+=reply.frames;
    for(let i=0;i<pcm.length;i+=4)stats.decodedPeak=Math.max(stats.decodedPeak,Math.abs(pcm.readFloatLE(i)));
    await route.fulfill({status:200,contentType:'application/octet-stream',body:pcm});
   } catch(error) {
    stats.error=error.message;
    await json(route,{ok:false,error:error.message},502).catch(()=>{});
   }
  });
 } catch(error) {codec.close();throw error;}
 return {close:codec.close,stats};
}

module.exports={startSpectroStreamListening};
