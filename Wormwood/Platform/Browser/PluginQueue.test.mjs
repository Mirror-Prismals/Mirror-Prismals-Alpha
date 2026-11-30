import test from 'node:test';
import assert from 'node:assert/strict';
import {createPluginQueue} from './PluginQueue.mjs';

const flush = () => new Promise(resolve => setImmediate(resolve));

test('independent tracks can finish out of order without mixing replies', async () => {
 const replies = new Map();
 const queue = createPluginQueue(({track, block}) => new Promise(resolve => replies.set(track + block, resolve)));
 const shared = new Uint8Array(128);
 const first = queue.submit({track:'a', block:1});
 const second = queue.submit({track:'b', block:1});
 const third = queue.submit({track:'a', block:2});
 assert.equal(queue.poll(first, shared), 0);
 await flush();
 assert.deepEqual([...replies.keys()], ['a1', 'b1']);
 replies.get('b1')({ok:true,audio:[[1,2]]});
 await flush();
 const size = queue.poll(second, shared);
 assert.deepEqual(JSON.parse(new TextDecoder().decode(shared.subarray(0,size))), {ok:true,audio:[[1,2]]});
 assert.equal(queue.poll(second, shared), -1);
 assert.equal(queue.poll(first, shared), 0);
 assert.equal(queue.poll(third, shared), 0);
 assert.equal(replies.has('a2'), false);
 replies.get('a1')({ok:true,audio:[[3,4]]});
 await flush();
 assert.equal(replies.has('a2'), true);
 assert(queue.poll(first, shared) > 0);
 replies.get('a2')({ok:true,audio:[[5,6]]});
 await flush();
 assert(queue.poll(third, shared) > 0);
});

test('discarded DSP still holds its track and slot until it settles', async () => {
 const release = new Map();
 const queue = createPluginQueue(({block}) => new Promise(resolve => release.set(block, resolve)));
 const shared = new Uint8Array(128);
 const id = queue.submit({track:'a', block:1});
 const skipped = queue.submit({track:'a', block:2});
 const next = queue.submit({track:'a', block:3});
 await flush();
 queue.discard(id);
 queue.discard(skipped);
 assert.equal(queue.poll(id, shared), -1);
 assert.equal(queue.poll(skipped, shared), -1);
 assert.equal(queue.poll(next, shared), 0);
 assert.deepEqual([...release.keys()], [1]);
 release.get(1)({ok:true});
 await flush();
 assert.deepEqual([...release.keys()], [1, 3]);
 release.get(3)({ok:true});
 await flush();
 assert(queue.poll(next, shared) > 0);
 queue.close();
 assert.equal(queue.submit({track:'b'}), -1);
});

test('unconsumed results have a fixed capacity', async () => {
 const queue = createPluginQueue(async () => ({}));
 for(let i=0;i<8;i++)assert(queue.submit({track:String(i)})>0);
 await flush();
 assert.equal(queue.submit({track:'overflow'}),0);
 assert(queue.poll(1,new Uint8Array(8))>0);
 assert(queue.submit({track:'overflow'})>0);
 queue.close();
});

test('a connection reset invalidates completed replies and bounds abandoned work', async () => {
 const release = [];
 const queue = createPluginQueue(() => new Promise(resolve => release.push(resolve)));
 for(let i=0;i<8;i++)assert(queue.submit({track:String(i)})>0);
 await flush();
 queue.reset();
 assert.equal(queue.poll(1,new Uint8Array(128)),-1);
 assert.equal(queue.submit({track:'new'}),0);
 for(const resolve of release)resolve({ok:true});
 await flush();
 assert(queue.submit({track:'new'})>8);
 queue.close();
});

test('reset clears waiting work and permits a new session behind a settling request', async () => {
 const release = [];
 const seen = [];
 const queue = createPluginQueue(({block}) => {
  seen.push(block);
  return new Promise(resolve => release.push(resolve));
 });
 const active = queue.submit({track:'a', block:1});
 const stale = queue.submit({track:'a', block:2});
 await flush();
 queue.reset();
 const fresh = queue.submit({track:'a', block:3});
 await flush();
 assert(fresh > stale);
 assert.deepEqual(seen, [1]);
 assert.equal(queue.poll(active, new Uint8Array(32)), -1);
 assert.equal(queue.poll(stale, new Uint8Array(32)), -1);
 release.shift()({ok:true});
 await flush();
 assert.deepEqual(seen, [1, 3]);
 release.shift()({ok:true});
 await flush();
 assert(queue.poll(fresh, new Uint8Array(32)) > 0);
});

function block(frame, frames, generation=1) {
 return {track:'a', sample_rate:48000, sequence:{frame, generation}, audio:Array(frames).fill([0,0])};
}

test('batches only the next contiguous blocks within the frame limit', async () => {
 const sent = [];
 const queue = createPluginQueue(async packet => {
  sent.push([packet.sequence]);
  return {ok:true};
 }, {
  canBatch:()=>true,
  processMany:async packets=>{
   sent.push(packets.map(packet=>packet.sequence));
   return packets.map(()=>({ok:true}));
  },
 });
 const ids = [
  queue.submit(block(0, 2048)),
  queue.submit(block(2048, 2048)),
  queue.submit(block(4096, 1024)),
  queue.submit(block(0, 128, 2)),
 ];
 await queue.waitForIdle();
 assert.deepEqual(sent, [
  [{frame:0,generation:1},{frame:2048,generation:1}],
  [{frame:4096,generation:1}],
  [{frame:0,generation:2}],
 ]);
 for (const id of ids) assert(queue.poll(id,new Uint8Array(32))>0);
});

test('waiting for idle includes in-flight work discarded during reset', async () => {
 let complete;
 let idle = false;
 const queue = createPluginQueue(() => new Promise(resolve => complete=resolve));
 const id = queue.submit({track:'a'});
 await flush();
 queue.reset();
 const drained = queue.waitForIdle().then(()=>{idle=true;});
 await flush();
 assert.equal(idle,false);
 complete({ok:true});
 await drained;
 assert.equal(idle,true);
 assert.equal(queue.poll(id,new Uint8Array(32)),-1);
});
