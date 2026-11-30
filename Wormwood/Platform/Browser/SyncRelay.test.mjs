import test from 'node:test';import assert from 'node:assert/strict';
import {relayCipher,parsePairingLink} from './SyncRelay.mjs';
test('encrypted envelopes bind host, request ID and direction; tampering is rejected',async()=>{
 const cipher=await relayCipher('ab'.repeat(32));const host='cd'.repeat(16),id='ef'.repeat(16),value={operation:'update',body:{revision:8}};
 const packet=await cipher.seal(host,id,'request',value);assert.deepEqual(await cipher.open(host,id,'request',packet),value);
 assert(!Buffer.from(packet,'base64').toString().includes('revision'));
 await assert.rejects(cipher.open(host,id,'response',packet));await assert.rejects(cipher.open(host,'00'.repeat(16),'request',packet));
 await assert.rejects(cipher.open('00'.repeat(16),id,'request',packet));
 const bytes=Buffer.from(packet,'base64');bytes[20]^=1;await assert.rejects(cipher.open(host,id,'request',bytes.toString('base64')));
});
test('pairing secret stays in URL fragment and rejects foreign origins',()=>{
 const fragment=`host=${'ab'.repeat(16)}&claim=${'cd'.repeat(32)}&key=${'ef'.repeat(32)}`;
 assert.equal(parsePairingLink('https://mirror.prismals.net/#'+fragment).key,'ef'.repeat(32));
 assert.throws(()=>parsePairingLink('https://evil.test/#'+fragment));assert.throws(()=>parsePairingLink('https://mirror.prismals.net/#host=no'));
});
