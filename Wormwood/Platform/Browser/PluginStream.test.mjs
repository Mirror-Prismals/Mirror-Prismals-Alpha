import test from 'node:test';import assert from 'node:assert/strict';import {createPluginStream} from './PluginStream.mjs';
test('compression applies only to copied audio; timing and held notes survive',async()=>{
 const original={sample_rate:48000,audio:[[.3,-.3]],held:Array(128).fill(0),sequence:10,track:'x'},before=structuredClone(original);
 const run=createPluginStream({quality:'opus-high',encode:async(audio,quality)=>{assert.equal(quality,'opus-high');return {frames:audio.length,codec:'opus',sample_rate:48000};},decode:async()=>[[.29,-.29]],send:async(path,p)=>{assert.equal(path,'plugin-process');assert.equal(p.audio,undefined);assert.deepEqual(p.held,original.held);assert.equal(p.sequence,10);return {ok:true,track:p.track,audio_stream:p.audio_stream};}});
 assert.deepEqual(await run('plugin-process',original),{ok:true,track:'x',audio:[[.29,-.29]]});assert.deepEqual(original,before);
});
test('raw default forwards unchanged; unsupported rates fail before processing',async()=>{
 let calls=0;const send=async(_,p)=>{calls++;return p;};const body={sample_rate:44100,audio:[[0,0]]};assert.equal(await createPluginStream({send})('plugin-process',body),body);
 await assert.rejects(createPluginStream({send,quality:'opus-economy'})('plugin-process',body),/48 kHz/);assert.equal(calls,1);
});

test('negotiated PCM preserves float32 samples and 44.1 kHz without JSON sample arrays',async()=>{
 const audio=[[Math.fround(0.123456),-0.5],[1,Math.fround(1/3)]];
 const stream=createPluginStream({packedPcm:true,send:async(_,value)=>{
  assert.equal(value.audio,undefined);
  assert.equal(value.audio_stream.codec,'pcm-f32');
  assert.equal(value.audio_stream.sample_rate,44100);
  return {ok:true,audio_stream:value.audio_stream};
 }});
 assert.deepEqual(await stream('plugin-process',{audio,sample_rate:44100}),{ok:true,audio});
});

test('packed batches keep span metadata and validate all reply shapes',async()=>{
 const blocks=[
  {sample_rate:48000,sequence:0,start_frame:48000,audio:[[.25,.5]]},
  {sample_rate:48000,sequence:1,start_frame:0,audio:[[-.25,0]]},
 ];
 let calls=0;
 const send=async(_,packet)=>{
  calls++;
  assert.equal(packet.session_id,'session');
  assert.deepEqual(packet.blocks.map(block=>block.start_frame),[48000,0]);
  assert(packet.blocks.every(block=>block.audio===undefined&&block.audio_stream.codec==='pcm-f32'));
  return {ok:true,blocks:packet.blocks.map(block=>({...block,ok:true}))};
 };
 const stream=createPluginStream({send,packedPcm:true});
 const result=await stream('plugin-process',{session_id:'session',blocks});
 assert.deepEqual(result.blocks.map(block=>block.audio),blocks.map(block=>block.audio));
 await assert.rejects(stream('plugin-process',{session_id:'session',blocks:Array(5).fill(blocks[0])}),/batch/);
 assert.equal(calls,1);
 const truncated=createPluginStream({send:async()=>({ok:true,blocks:[]}),packedPcm:true});
 await assert.rejects(truncated('plugin-process',{blocks}),/batch reply/);
});
