import test from 'node:test';
import assert from 'node:assert/strict';
import {acquireSessionLease} from './SessionLease.mjs';
test('only one engine holds a local copy; release permits reopening', async () => {
 const held = new Set();
 const locks = {async request(name, options, action) {
  assert.equal(options.ifAvailable, true);
  if (held.has(name)) return action(null);
  held.add(name); try { return await action({name}); } finally { held.delete(name); }
 }};
 const release = await acquireSessionLease('a', locks);
 await assert.rejects(acquireSessionLease('a', locks), /another tab/);
 const releaseOther = await acquireSessionLease('b', locks); releaseOther();
 release(); await new Promise(resolve => setTimeout(resolve, 0));
 (await acquireSessionLease('a', locks))();
});
test('missing lock API fails closed', async () => {
 await assert.rejects(acquireSessionLease('a', {}), /Web Locks/);
});
