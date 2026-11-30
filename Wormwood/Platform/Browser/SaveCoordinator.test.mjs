import test from 'node:test';
import assert from 'node:assert/strict';
import {createSaveCoordinator} from './SaveCoordinator.mjs';
test('checkpoint waits for prior IndexedDB transactions and its own transaction', async () => {
 const releases = [], writes = []; let request;
 const saves = createSaveCoordinator({request: id => {request = id;}, write: files => new Promise(resolve => {writes.push(files); releases.push(resolve);})});
 const first = saves.receive({files: ['first']});
 let complete = false; const checkpoint = saves.checkpoint().then(() => {complete = true;});
 const second = saves.receive({files: ['latest'], checkpoint: request});
 await new Promise(resolve => setTimeout(resolve, 0));
 assert.deepEqual(writes, [['first']]); assert.equal(complete, false);
 releases.shift()(); await first;
 await new Promise(resolve => setTimeout(resolve, 0));
 assert.deepEqual(writes, [['first'], ['latest']]); assert.equal(complete, false);
 releases.shift()(); await second; await checkpoint; assert.equal(complete, true);
});
test('storage failure rejects checkpoint and never reports an older save as current', async () => {
 let request;
 const saves = createSaveCoordinator({request: id => {request = id;}, write: async () => {throw Error('Quota exceeded');}});
 const checkpoint = saves.checkpoint();
 const rejected = assert.rejects(checkpoint, /Quota exceeded/);
 await assert.rejects(saves.receive({files: [1], checkpoint: request}), /Quota exceeded/);
 await rejected; await assert.rejects(saves.checkpoint(), /Quota exceeded/);
});
test('unchanged checkpoint is acknowledged, missing frame times out, shutdown rejects pending', async () => {
 let request;
 const saves = createSaveCoordinator({request: id => {request = id;}, write: async () => {}, timeout: 20});
 const done = saves.checkpoint(); await saves.receive({checkpoint: request}); await done;
 await assert.rejects(saves.checkpoint(), /fresh checkpoint/);
 const pending = saves.checkpoint(); saves.close(); await assert.rejects(pending, /stopped/);
});
test('busy engine rejects only that checkpoint and allows a later successful save', async () => {
 let request;
 const saves=createSaveCoordinator({request:id=>{request=id;},write:async()=>{}});
 const busy=saves.checkpoint();const rejected=assert.rejects(busy,/Stop recording/);
 await saves.receive({checkpoint:request,checkpointError:'Stop recording before syncing'});await rejected;
 const later=saves.checkpoint();await saves.receive({checkpoint:request});await later;
});
test('one fresh checkpoint satisfies simultaneous callers without timing out', async () => {
 let request;
 const saves=createSaveCoordinator({request:id=>{request=id;},write:async()=>{}});
 const first=saves.checkpoint(),second=saves.checkpoint();
 await saves.receive({checkpoint:request,checkpointRevision:42});
 assert.deepEqual(await Promise.all([first,second]),[{revision:42},{revision:42}]);
});
