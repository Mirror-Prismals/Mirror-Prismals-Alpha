// Real WebCodecs -> libopus -> WebCodecs interoperability. Synthetic audio only.
const {chromium}=require('../browser/runtime/node_modules/playwright');
const fs=require('node:fs'),path=require('node:path'),os=require('node:os'),assert=require('node:assert/strict'),{spawnSync}=require('node:child_process');
const root=path.resolve(__dirname,'../..'),tmp=fs.mkdtempSync(path.join(os.tmpdir(),'mirror-opus-check-')),moduleCode=fs.readFileSync(path.join(root,'Platform/Browser/RemoteAudioCodec.mjs'),'utf8');
function run(cmd,args,options={}){const r=spawnSync(cmd,args,{encoding:'utf8',maxBuffer:4*1024*1024,...options});if(r.status!==0)throw Error(`${path.basename(cmd)} failed: ${r.stderr}`);return r.stdout;}
function native(body){return JSON.parse(run(path.join(tmp,'codec'),[],{input:JSON.stringify(body)}));}
function audio(frames){return Array.from({length:frames},(_,i)=>[.15*Math.sin(i*.12)+.05*Math.cos(i*.031),.13*Math.sin(i*.077)-.06*Math.cos(i*.043)]);}
function signal(a,b){let e=0,p=0,cross=0,q=0;for(let i=0;i<a.length;i++)for(let c=0;c<2;c++){e+=(a[i][c]-b[i][c])**2;p+=a[i][c]**2;q+=b[i][c]**2;cross+=a[i][c]*b[i][c];}return {snrDb:10*Math.log10(p/e),correlation:cross/Math.sqrt(p*q)};}
(async()=>{let browser;try{
 run('clang',['-Wall','-Wextra','-Werror','-c',path.join(__dirname,'OpusShim.c'),'-o',path.join(tmp,'opus.o')]);
 run('swiftc',['-module-cache-path',path.join(tmp,'cache'),path.join(__dirname,'OpusCodec.swift'),path.join(__dirname,'check_opus_codec.swift'),path.join(tmp,'opus.o'),'-o',path.join(tmp,'codec')]);
 browser=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:true});const page=await browser.newPage();
 await page.route('http://localhost/**',r=>r.fulfill({contentType:r.request().url().endsWith('.mjs')?'text/javascript':'text/html',body:r.request().url().endsWith('.mjs')?moduleCode:'<!doctype html><title>Isolated Opus check</title>'}));
 await page.goto('http://localhost/');await page.evaluate(async()=>{window.codec=await import('/codec.mjs');});
 const capabilities=await page.evaluate(()=>codec.probeRemoteAudioCodecs());assert.equal(capabilities['opus-high'],true);assert.equal(capabilities['opus-economy'],true);
 const results=[];
 for(const quality of ['opus-high','opus-economy'])for(const frames of [1,120,128,960,1024,2048]){
  const source=audio(frames);const encoded=await page.evaluate(async({source,quality})=>codec.encodeRemoteAudio(source,quality),{source,quality});
  const round=native({operation:'roundtrip',stream:encoded,quality});assert.equal(round.audio.length,frames);
  const decoded=await page.evaluate(({stream})=>codec.decodeRemoteAudio(stream),{stream:round.stream});assert.equal(decoded.length,frames);assert(decoded.flat().every(Number.isFinite));
  const own=await page.evaluate(({stream})=>codec.decodeRemoteAudio(stream),{stream:encoded});
  let maxInteropError=0;for(let i=0;i<frames;i++)for(let c=0;c<2;c++)maxInteropError=Math.max(maxInteropError,Math.abs(own[i][c]-round.audio[i][c]));assert(maxInteropError<.00002,`Browser and native decoding mismatch ${maxInteropError}`);
  const directNative=native({operation:'encode',audio:source,quality});const nativeDecoded=await page.evaluate(({stream})=>codec.decodeRemoteAudio(stream),{stream:directNative});assert.equal(nativeDecoded.length,frames);
  const comparison=signal(source,decoded);if(frames>=960)assert(comparison.correlation>.8,'Wrong frame alignment or missing signal');
  const bytes=encoded.packets.reduce((n,p)=>n+Buffer.from(p,'base64').length,0);results.push({quality,frames,packetBytes:bytes,rawPcmBytes:frames*8,packets:encoded.packets.length,skip:encoded.skip,maxInteropError,...comparison});
 }
 // Reject malicious shapes in both implementations before unbounded decode.
 const valid=await page.evaluate(()=>codec.encodeRemoteAudio(Array.from({length:1024},()=>[0,0]),'opus-high'));
 for(const patch of [{frames:0},{frames:2049},{skip:961},{packets:['not base64']},{sample_rate:44100},{packets:Array(5).fill('AA==')}]){const bad={...valid,...patch};const r=spawnSync(path.join(tmp,'codec'),[],{input:JSON.stringify({operation:'decode',stream:bad}),encoding:'utf8'});assert.notEqual(r.status,0);await assert.rejects(page.evaluate(stream=>codec.decodeRemoteAudio(stream),bad));}
 const report={date:new Date().toISOString(),browser:browser.version(),capabilities,results,malformedRejected:6,scope:'Independent bounded blocks; browser WebCodecs and installed native libopus, no network, no native plug-in or recording mutation.',limitations:['Independent codec resets and padding are a compatibility prototype, not the final continuous streaming encoder.','Lossy audio is not bit-identical to the input; quality requires listening on real material.','Frame delay is removed per block, but this does not measure transport latency.']};
 const out=path.join(root,'output/session-host/opus-codec-check.json');fs.mkdirSync(path.dirname(out),{recursive:true});fs.writeFileSync(out,JSON.stringify(report,null,2)+'\n');console.log(JSON.stringify(report,null,2));
 }finally{await browser?.close();fs.rmSync(tmp,{recursive:true,force:true});}})().catch(e=>{console.error(e);process.exitCode=1});
