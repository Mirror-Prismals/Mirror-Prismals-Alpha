import test from 'node:test';import assert from 'node:assert/strict';
import {createPluginRelay} from './PluginRelay.mjs';import {relayCipher} from './SyncRelay.mjs';
const host='ab'.repeat(16),root='https://api.example.test/api/sync/hosts/'+host;
test('audio lane authenticates ciphertext by request ID without exposing PCM',async()=>{
 const cipher=await relayCipher('bc'.repeat(32)),seen=[];
 const relay=createPluginRelay({root,host,epoch:'ef'.repeat(16),cipher,fetcher:async(url,options)=>{assert.equal(url,root+'/plugin-requests');assert.equal(options.credentials,'include');assert(!options.body.includes('sample_rate'));const input=JSON.parse(options.body);seen.push(input.sequence);const value=await cipher.open(host,input.id,'request',input.packet);assert(['plugin-process','plugin-capabilities'].includes(value.operation));return Response.json({packet:await cipher.seal(host,input.id,'response',{ok:true,value:value.body})});}});
 assert.deepEqual(await relay.request('plugin-process',{sample_rate:48000,audio:[[.2,.3]]}),{sample_rate:48000,audio:[[.2,.3]]});await relay.request('plugin-capabilities');assert.deepEqual(seen,[1,2]);
});
test('DSP errors and timeouts are never retried',async()=>{
 let calls=0;const cipher=await relayCipher('bc'.repeat(32));const relay=createPluginRelay({root,host,epoch:'ef'.repeat(16),cipher,fetcher:async()=>{calls++;return Response.json({error:'revoked'}, {status:403});}});
 await assert.rejects(relay.request('plugin-process'),/revoked/);await assert.rejects(relay.request('plugin-process'),/disconnected/);assert.equal(calls,1);
 const stalled=createPluginRelay({root,host,epoch:'ef'.repeat(16),cipher,timeoutMs:5,fetcher:(_,o)=>new Promise((_,reject)=>o.signal.addEventListener('abort',()=>reject(Error('aborted'))))});await assert.rejects(stalled.request('plugin-process'),/interrupted/);
});
test('disconnect invalidates late results and unsupported operations never reach server',async()=>{
 const cipher=await relayCipher('bc'.repeat(32));let respond;const relay=createPluginRelay({root,host,epoch:'ef'.repeat(16),cipher,fetcher:async(_,options)=>new Promise(resolve=>respond=async()=>{const input=JSON.parse(options.body);resolve(Response.json({packet:await cipher.seal(host,input.id,'response',{ok:true,value:{ok:true}})}));})});
 await assert.rejects(relay.request('session-update'),/Unsupported/);const request=relay.request('plugin-process');while(!respond)await new Promise(r=>setImmediate(r));relay.close();await respond();await assert.rejects(request,/interrupted/);
});
