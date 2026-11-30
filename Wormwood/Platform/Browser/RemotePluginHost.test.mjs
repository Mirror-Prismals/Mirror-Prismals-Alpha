import test from 'node:test';import assert from 'node:assert/strict';import {createRemotePluginHost} from './RemotePluginHost.mjs';
const packet=(frame=0,generation=1)=>({track:'a',audio:[[0,0]],sample_rate:48000,start_frame:frame,clock:[120,0,4,4],held:Array(128).fill(0),tuned:[],bend:0,sequence:{generation,frame}});
const reply=p=>({ok:true,track:p.track,audio:[[.2,.2]],sample_rate:p.sample_rate,generation:p.generation,sequence:p.sequence,plugin_latency_frames:null});
test('producer batching follows an explicit live binding',()=>{const host=createRemotePluginHost({send:async()=>{}});assert.equal(host.isEnabled(),false);host.bind({sessionId:'s',revision:0});assert.equal(host.isEnabled(),true);host.disconnect();assert.equal(host.isEnabled(),false);});
test('passes notes and audio; loops preserve generation and seek resets it',async()=>{const calls=[];const host=createRemotePluginHost({send:async(_,p)=>{calls.push(p);return reply(p);}});host.bind({sessionId:'s',revision:2});await host.process(packet());const loop=packet(1);loop.start_frame=0;await host.process(loop);await host.process(packet(0,2));assert.equal(calls[0].generation,calls[1].generation);assert.notEqual(calls[1].generation,calls[2].generation);assert.deepEqual(calls.map(p=>p.sequence),[0,1,0]);assert.equal(calls[0].held.length,128);});
test('missing connection, unsupported bends, transport failure and late output never substitute dry PCM',async()=>{let done;const host=createRemotePluginHost({send:(_,p)=>new Promise(r=>done=()=>r(reply(p)))});assert.equal((await host.process(packet())).ok,false);host.bind({sessionId:'s',revision:0});assert.equal((await host.process({...packet(),bend:1})).ok,false);const pending=host.process(packet());host.disconnect();done();assert.equal((await pending).ok,false);});
test('internet failures explain that the host connection must be renewed',async()=>{const host=createRemotePluginHost({send:async()=>{throw Error('offline');}});host.bind({sessionId:'s',revision:0,internet:true});const result=await host.process(packet());assert.match(result.error,/Disconnect and reconnect the desktop host/);assert.doesNotMatch(result.error,/Toggle/);});

test('local batches keep loop clocks and reserve consecutive DSP sequences',async()=>{
 const calls=[];
 const host=createRemotePluginHost({send:async(op,value)=>{
  assert.equal(op,'plugin-process');
  calls.push(value);
  return value.blocks?{ok:true,blocks:value.blocks.map(reply)}:reply(value);
 }});
 host.bind({sessionId:'s',revision:2,batch:true});
 assert.equal(host.supportsBatch(),true);
 const loop={...packet(1),start_frame:0,clock:[99,0,4,4]};
 const output=await host.processMany([packet(),loop,packet(2)]);
 assert.equal(output.length,3);
 assert(output.every(block=>block.ok&&block.audio[0][0]===.2));
 const [batch]=calls;
 assert.equal(batch.session_id,'s');
 assert.equal(batch.revision,2);
 assert.deepEqual(batch.blocks.map(block=>[block.sequence,block.start_frame,block.bpm]),[[0,0,120],[1,0,99],[2,2,120]]);
 await host.process(packet(3));
 assert.equal(calls[1].sequence,3);
 assert.equal(calls[1].generation,batch.blocks[0].generation);
});

test('invalid or unnegotiated batches never reach the desktop',async()=>{
 let calls=0;
 const host=createRemotePluginHost({send:async()=>{calls++;}});
 host.bind({sessionId:'s',revision:0,internet:true,batch:true});
 assert.equal(host.supportsBatch(),false);
 assert((await host.processMany([packet(),packet(1)])).every(block=>!block.ok));
 host.bind({sessionId:'s',revision:0,batch:true});
 assert((await host.processMany([packet(),packet(2)])).every(block=>!block.ok));
 assert.equal(calls,0);
});

test('an invalid batch reply fails the whole request without replaying DSP',async()=>{
 const calls=[];
 const host=createRemotePluginHost({send:async(_,value)=>{
  calls.push(value);
  return {ok:true,blocks:[reply(value.blocks[0]),reply(value.blocks[0])]};
 }});
 host.bind({sessionId:'s',revision:0,batch:true});
 assert((await host.processMany([packet(),packet(1)])).every(block=>!block.ok));
 assert.equal((await host.process(packet(2))).ok,false);
 assert.equal(calls.length,1);
});
