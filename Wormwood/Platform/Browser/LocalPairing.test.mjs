import test from 'node:test';import assert from 'node:assert/strict';import {localPairingState,localContinuation,parseLocalPairingLink} from './LocalPairing.mjs';
const token='a'.repeat(48);
const hosted='https://mirror.prismals.net';
const link='http://127.0.0.1:18749/#'+token;
test('local continuation is explicit and never exposes the key in a query',()=>{const url='http://127.0.0.1:8771/?local-preview=1';const hash=localContinuation(url,token);assert.deepEqual(localPairingState(url+'#'+hash),{link:'http://127.0.0.1:18749/#'+token,resume:true});assert.equal(localPairingState('http://127.0.0.1:8771/#'+hash).resume,false);});
test('only the first-party HTTPS page and loopback preview accept pairing fragments',()=>{for(const url of ['https://mirror.prismals.net.example/#local-host='+token,'http://mirror.prismals.net/#local-host='+token,'https://mirror.prismals.net:8443/#local-host='+token,'http://127.0.0.1/#local-host=bad','http://127.0.0.1/#local-host='+token+'&other=1'])assert.equal(localPairingState(url),null);assert.equal(localContinuation('https://example.test/',token),'');});
test('hosted pairing requires the desktop loopback URL and resumes only during copy navigation',()=>{
 assert.deepEqual(parseLocalPairingLink(link,hosted),{token,directOrigin:'http://127.0.0.1:18749'});
 assert.equal(parseLocalPairingLink(link,'https://example.test'),null);
 for(const url of [link.replace('18749','18769'),link.replace('127.0.0.1','localhost'),link.replace('/#','/other#'),link.replace('/#','/?test#'),link.replace('127.0.0.1','name@127.0.0.1')])assert.equal(parseLocalPairingLink(url,hosted),null);
 const entry=`${hosted}/#local-host=${token}`;
 assert.deepEqual(localPairingState(entry),{link,resume:false});
 assert.equal(localPairingState(entry+'&resume=1').resume,false);
 const copy=`${hosted}/?host-session=1`;
 assert.deepEqual(localPairingState(copy+'#'+localContinuation(copy,token)),{link,resume:true});
});
