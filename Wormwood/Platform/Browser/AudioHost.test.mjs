import test from 'node:test';
import assert from 'node:assert/strict';
import {createAudioHost} from './AudioHost.mjs';

test('remote producer batching changes without changing the device PCM queue',async()=>{
 const oldContext=globalThis.AudioContext,oldNode=globalThis.AudioWorkletNode;
 globalThis.AudioContext=class{sampleRate=48000;destination={};audioWorklet={addModule:async()=>{}};async resume(){}};
 globalThis.AudioWorkletNode=class{connect(){}disconnect(){}};
 try{
  let requested=128;
  const audio=await createAudioHost({preparationFrames:()=>requested});
  const shared=audio.shared;
  assert.equal(audio.request(3),128);assert.equal(audio.request(1),8192);
  requested=1024;
  assert.equal(audio.request(3),1024);assert.equal(audio.request(1),8192);
  assert.equal(audio.shared,shared);
  requested=4096;assert.equal(audio.request(3),128);
  requested=128;assert.equal(audio.request(3),128);
 }finally{globalThis.AudioContext=oldContext;globalThis.AudioWorkletNode=oldNode;}
});
