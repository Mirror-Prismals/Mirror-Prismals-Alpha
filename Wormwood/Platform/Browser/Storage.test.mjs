import test from 'node:test';
import assert from 'node:assert/strict';
import {openSaves,sessionStoreName,validateSavePath} from './Storage.mjs';

// Tiny transaction driver exercises completion/abort paths without depending
// on a DOM emulator. Browser integration separately uses real IndexedDB.
function driver() {
 const files = new Map();let commits=0, failCommit=false,closed=false;
 const indexedDB={open(){
  const request={};queueMicrotask(()=>{
   request.result={
    createObjectStore(){},close(){closed=true;},
    transaction(_name,mode){
     const next=new Map(files),tx={error:null},requests=[];let aborted=false;
     tx.abort=()=>{aborted=true;};
     tx.objectStore=()=>({
      put(bytes,path){next.set(path,bytes.slice());},delete(path){next.delete(path);},
      get(path){const request={};requests.push(()=>request.result=next.get(path));return request;},
      count(){const request={};requests.push(()=>{request.result=next.size;request.onsuccess?.();});return request;},
      getAllKeys(){const request={};requests.push(()=>request.result=[...next.keys()].sort());return request;},
      getAll(){const request={};requests.push(()=>request.result=[...next.keys()].sort().map(path=>next.get(path)));return request;}
     });
     queueMicrotask(()=>{
      if(failCommit&&mode==='readwrite'){tx.error=Error('quota exceeded');aborted=true;}
      if(aborted){tx.onabort?.();return;}
      requests.forEach(fn=>fn());if(aborted){tx.onabort?.();return;}if(mode==='readwrite'){files.clear();for(const pair of next)files.set(...pair);commits++;}
      tx.oncomplete?.();
     });return tx;
    }
   };request.onupgradeneeded?.();request.onsuccess?.();
  });return request;
 }};
 return {indexedDB,files,get commits(){return commits;},get closed(){return closed;},set fail(value){failCommit=value;}};
}

test('write resolves only after atomic transaction completion and snapshots caller bytes',async()=>{
 const d=driver(),s=await openSaves('test',{indexedDB:d.indexedDB}),bytes=new Uint8Array([1,2]);
 const saving=s.write([{path:'USER/a',bytes},{path:'USER/b',bytes:new Uint8Array([3])}]);bytes[0]=9;
 assert.equal(d.commits,0);await saving;assert.equal(d.commits,1);
 assert.deepEqual([...await s.read('USER/a')],[1,2]);
 assert.deepEqual((await s.load()).map(f=>f.path),['USER/a','USER/b']);
 assert.deepEqual((await s.readFiles(['USER/b','USER/missing'])).map(f=>f.path),['USER/b']);
 const copy=await s.read('USER/a');copy[0]=8;assert.equal((await s.read('USER/a'))[0],1);
 await s.remove(['USER/a']);assert.equal(await s.read('USER/a'),undefined);
 s.close();assert(d.closed);
});

test('bad batch or quota abort never leaves partially saved data',async()=>{
 const d=driver(),s=await openSaves('test',{indexedDB:d.indexedDB});
 await assert.rejects(s.write([{path:'USER/a',bytes:new Uint8Array([1])},{path:'../outside',bytes:new Uint8Array([2])}]),/Invalid save/);
 assert.equal(d.files.size,0);assert.equal(d.commits,0);
 d.fail=true;await assert.rejects(s.write([{path:'USER/a',bytes:new Uint8Array([1])}]),/quota/);
 assert.equal(d.files.size,0);assert.equal(d.commits,0);
});

test('save paths reject traversal, empty components and prefix lookalikes',()=>{
 for(const path of ['USER/../x','USER/./x','USER//x','USER/x/','/USER/x','USER\\x','settings.json/x','settings.jsonBAD','USER/x\0','bad','USER/']) assert.throws(()=>validateSavePath(path));
 for(const path of ['USER/a.json','USER/Workstation/Current.wormwood','settings.json','vegetation.json']) assert.equal(validateSavePath(path),path);
 assert.equal(sessionStoreName('https://mirror.prismals.net/'),'mirror-game');
 assert.equal(sessionStoreName('https://mirror.prismals.net/?host-session=1'),'mirror-host-preview');
 assert.equal(sessionStoreName('https://mirror.prismals.net/?host-session=abc-123'),'mirror-host-preview-abc-123');
 assert.throws(()=>sessionStoreName('https://mirror.prismals.net/?host-session=..'));
});


test('new-copy writes reject any populated store and quota failures stay atomic', async()=>{
 const d=driver(),s=await openSaves('new-copy',{indexedDB:d.indexedDB});
 const bytes=new Uint8Array([1,2]);const first=s.writeIfEmpty([{path:'USER/a',bytes},{path:'USER/base',bytes:new Uint8Array([3])}]);bytes[0]=9;await first;
 await assert.rejects(s.writeIfEmpty([{path:'USER/a',bytes:new Uint8Array([8])}]),/already exists/);
 assert.deepEqual([...await s.read('USER/a')],[1,2]);assert.deepEqual([...await s.read('USER/base')],[3]);assert.equal(d.commits,1);
 const failed=driver(),q=await openSaves('quota',{indexedDB:failed.indexedDB});failed.fail=true;
 await assert.rejects(q.writeIfEmpty([{path:'USER/a',bytes:new Uint8Array([1])}]),/quota/);assert.equal(failed.files.size,0);
 await assert.rejects(q.writeIfEmpty([{path:'bad',bytes:new Uint8Array([1])}]),/Invalid save/);
});
