import test from 'node:test';
import assert from 'node:assert/strict';
import {createSessionCopies, serializeCopyBackup, validateCopyProject, PROJECT_PATH, BASE_PATH, SESSION_CONTAINER_LIMIT} from './SessionCopies.mjs';

const encoder = new TextEncoder();
const project = () => ({version:1,tracks:{a:{id:'a',name:'Piano'}},track_order:['a'],clips:{},clip_order:[],plugins:[]});
const base = (value = project()) => ({session_id:'ab'.repeat(32),revision:4,plugins:[],project:value});
function storage() {
 const databases = new Map(); let failName = null, counter = 0;
 const openStore = async name => {
  if (!databases.has(name)) databases.set(name,new Map());
  const files = databases.get(name);
  return {
   async load() { return [...files].map(([path,bytes]) => ({path,bytes:bytes.slice()})); },
   async write(batch) {
    if (name === failName) throw Error('quota exceeded');
    const next = batch.map(file => ({path:file.path,bytes:file.bytes.slice()}));
    for (const file of next) files.set(file.path,file.bytes);
   },
   async writeIfEmpty(batch) {
    if (files.size) throw Error('This local copy already exists');
    if (name === failName) throw Error('quota exceeded');
    for (const file of batch) files.set(file.path,file.bytes.slice());
   },
   async remove(paths) { for (const path of paths) files.delete(path); },
   close() {}
  };
 };
 const api = createSessionCopies({openStore,randomId:()=>`test-${++counter}`,now:()=>1700000000000 + counter});
 return {databases,api,openStore,fail(name) {failName = name;}};
}

test('host copies retain their ancestor and register across fresh library instances',async()=>{
 const s = storage(), original = project(), ancestor = base(original);
 const id = await s.api.createCopy({project:original,base:ancestor,label:'First song'});
 original.tracks.a.name = 'Modified after saving';
 const read = await s.api.readCopy(id);
 assert.equal(read.project.tracks.a.name,'Piano');
 assert.deepEqual(read.base.project.tracks,read.project.tracks);
 const fresh = createSessionCopies({openStore:s.openStore});
 const entries = await fresh.listCopies();
 assert.deepEqual(entries.map(entry=>({id:entry.id,label:entry.label,baseRevision:entry.baseRevision})),[{id,label:'First song',baseRevision:4}]);
 assert.equal(entries[0].session_id,ancestor.session_id);
 await fresh.registerCopy(id,{label:'Renamed'});
 assert.equal((await fresh.listCopies())[0].label,'Renamed');
});

test('registering a checkpoint advances its saved time while retaining the name',async()=>{
 const s=storage();let timestamp=10;
 const api=createSessionCopies({openStore:s.openStore,randomId:()=> 'timestamp-copy',now:()=>timestamp});
 const id=await api.createCopy({project:project(),base:base(),label:'My session'});
 assert.equal((await api.listCopies())[0].lastSaved,10);
 timestamp=20;await api.registerCopy(id);
 const entry=(await api.listCopies())[0];assert.equal(entry.lastSaved,20);assert.equal(entry.label,'My session');
 await api.registerCopy(id,{lastSaved:15});assert.equal((await api.listCopies())[0].lastSaved,15);
});

test('backup round trip creates a separate copy and cannot overwrite an existing ID',async()=>{
 const s=storage(), id=await s.api.createCopy({project:project(),base:base(),label:'Song'});
 const exported=await s.api.exportCopy(id), imported=await s.api.importCopy(exported);
 assert.notEqual(id,imported);
 assert.deepEqual((await s.api.readCopy(id)).project,(await s.api.readCopy(imported)).project);
 await assert.rejects(s.api.createCopy({id,project:project(),base:base()}),/already exists/);
 assert.equal((await s.api.listCopies()).length,2);
});

test('standalone projects back up without inventing a host identity',async()=>{
 const s=storage(), text=serializeCopyBackup({project:project(),label:'Offline song'});
 const parsed=JSON.parse(text);assert.equal(parsed.base,null);
 const id=await s.api.importCopy(text), read=await s.api.readCopy(id), entry=(await s.api.listCopies())[0];
 assert.equal(read.base,null);assert.equal(entry.session_id,null);assert.equal(entry.baseRevision,null);
 assert.equal(entry.label,'Offline song');
});

test('metadata whitelist excludes credentials and caller-supplied arbitrary paths',async()=>{
 const s=storage(), data=base();
 data.key='private-key';data.claim='private-claim';data.relay='https://wrong.test';
 const id=await s.api.createCopy({project:project(),base:data,label:'Song',wallet:'not stored'});
 const exported=await s.api.exportCopy(id);
 for(const secret of ['private-key','private-claim','https://wrong.test','wallet']) assert(!exported.includes(secret));
 const backup=JSON.parse(exported);backup.files=[{path:'../../x',bytes:'anything'}];backup.claim='leak';
 const imported=await s.api.importCopy(JSON.stringify(backup));
 const paths=[...s.databases.get('mirror-host-preview-'+imported).keys()];
 assert.deepEqual(paths.sort(),[PROJECT_PATH,BASE_PATH].sort());
 assert(!(await s.api.exportCopy(imported)).includes('leak'));
});

test('catalog quota failure preserves a recoverable project and reports its ID',async()=>{
 const s=storage();s.fail('mirror-session-library');let failed;
 try {await s.api.createCopy({project:project(),base:base()});}catch(error){failed=error;}
 assert(failed);assert.equal(failed.copyId,'test-1');
 assert.equal((await s.api.readCopy(failed.copyId)).project.tracks.a.name,'Piano');
 assert.equal((await s.api.listCopies()).length,0);
 s.fail(null);await s.api.registerCopy(failed.copyId);
 assert.equal((await s.api.listCopies())[0].id,failed.copyId);
});

test('forgetting a copy removes only its catalog entry, not its saved content',async()=>{
 const s=storage(), id=await s.api.createCopy({project:project(),base:base()});
 await s.api.forgetCopy(id);assert.equal((await s.api.listCopies()).length,0);
 assert.equal((await s.api.readCopy(id)).project.tracks.a.name,'Piano');
 await s.api.registerCopy(id);assert.equal((await s.api.listCopies()).length,1);
});

test('existing unregistered host copy can be recovered from its local ID',async()=>{
 const s=storage(), store=await s.openStore('mirror-host-preview');
 await store.write([{path:PROJECT_PATH,bytes:encoder.encode(JSON.stringify(project()))},{path:BASE_PATH,bytes:encoder.encode(JSON.stringify(base()))}]);
 await s.api.registerCopy('1',{label:'Recovered'});
 assert.equal((await s.api.listCopies())[0].id,'1');
});

test('malformed backup or base is rejected before any project is created',async()=>{
 const s=storage();
 await assert.rejects(s.api.importCopy('{}'),/Unsupported/);
 await assert.rejects(s.api.importCopy(JSON.stringify({format:'mirror-session-backup',version:1,project:project(),base:{...base(),revision:-1},label:'No'})),/Invalid host/);
 await assert.rejects(s.api.createCopy({id:'../../bad',project:project(),base:base()}),/identifier/);
 assert.equal(s.databases.size,0);
 assert.throws(()=>validateCopyProject({...project(),tracks:null}),/Invalid Mirror/);
 assert.throws(()=>validateCopyProject({...project(),version:2}),/Invalid Mirror/);
 const dangerous=JSON.parse(JSON.stringify(project()).replace('"tracks":{','"tracks":{"__proto__":{},'));
 assert.throws(()=>validateCopyProject(dangerous),/Invalid key/);
 const circular=project();circular.other=circular;
 assert.throws(()=>validateCopyProject(circular),/Circular/);
 const nested=project();nested.other={};let cursor=nested.other;for(let i=0;i<129;i++)cursor=cursor.next={};
 assert.throws(()=>validateCopyProject(nested),/nested too deeply/);
 assert.throws(()=>validateCopyProject({...project(),zero:NaN}),/Invalid number/);
});

test('deep untrusted JSON is rejected before parse and bracket text is not nesting',async()=>{
 const s=storage();
 await assert.rejects(s.api.importCopy('['.repeat(133)+'0'+']'.repeat(133)),/nested too deeply/);
 const value=project();value.caption='['.repeat(300)+'"\\'+']'.repeat(300);
 const id=await s.api.importCopy(serializeCopyBackup({project:value}));
 assert.equal((await s.api.readCopy(id)).project.caption,value.caption);
});

test('dense sample-array validation does not enumerate one key per sample',()=>{
 const value=project();
 value.samples=new Proxy(new Array(100000).fill(0.125),{ownKeys(){throw Error('Sample keys should not be materialized');}});
 assert.doesNotThrow(()=>validateCopyProject(value));
 assert.throws(()=>validateCopyProject({...project(),samples:new Array(2)}),/Invalid property/);
});

test('object amplification and over-wide maps are rejected with explicit preview limits',async()=>{
 const s=storage(),containers='['+'[],'.repeat(SESSION_CONTAINER_LIMIT*2+16)+'[]]';
 await assert.rejects(s.api.importCopy(containers),/too many objects or arrays/);
 const wide='{'+'"a":0,'.repeat(65536)+'"z":0}';
 await assert.rejects(s.api.importCopy(wide),/too many fields/);
 const value=project();value.other=new Array(SESSION_CONTAINER_LIMIT).fill(null).map(()=>[]);
 assert.throws(()=>validateCopyProject(value),/too many objects or arrays/);
});

test('backup round trip preserves JSON escapes and UTF-16 edge cases',async()=>{
 const s=storage(), value=project();value.caption='✦😀\u0000\b\t\r\n\\"\ud800\udfff';
 const id=await s.api.importCopy(serializeCopyBackup({project:value}));
 assert.equal((await s.api.readCopy(id)).project.caption,value.caption);
});

test('individual project and ancestor limits are checked before storage',async()=>{
 const s=storage(), oversized=project();oversized.payload='x'.repeat(64*1024*1024);
 await assert.rejects(s.api.createCopy({project:oversized,base:null}),/64 MiB/);
 await assert.rejects(s.api.createCopy({project:project(),base:base(oversized)}),/64 MiB/);
 assert.equal(s.databases.size,0);
});

test('corrupt catalog is not silently presented as an empty library',async()=>{
 const s=storage(), store=await s.openStore('mirror-session-library');
 await store.write([{path:'USER/copies/test-1.json',bytes:encoder.encode('{broken')}]);
 await assert.rejects(s.api.listCopies());
});


test('two creators of the same copy ID preserve exactly one complete project and ancestor',async()=>{
 const s=storage(),first=project(),second=project();first.tracks.a.name='First';second.tracks.a.name='Second';
 const results=await Promise.allSettled([
  s.api.createCopy({id:'same-id',project:first,base:base(first),label:'First'}),
  s.api.createCopy({id:'same-id',project:second,base:base(second),label:'Second'})
 ]);
 assert.equal(results.filter(result=>result.status==='fulfilled').length,1);
 assert.match(results.find(result=>result.status==='rejected').reason.message,/already exists/);
 const saved=await s.api.readCopy('same-id');assert.equal(saved.project.tracks.a.name,'First');assert.equal(saved.base.project.tracks.a.name,'First');
 assert.equal((await s.api.listCopies())[0].label,'First');
});

test('copy snapshots are fixed before database opening and caller mutation',async()=>{
 const s=storage(),value=project(),ancestor=base(structuredClone(value));let opened;
 const pending=new Promise(resolve=>{opened=resolve;});
 const api=createSessionCopies({openStore:async name=>{await pending;return s.openStore(name);}});
 const saving=api.createCopy({id:'snapshot',project:value,base:ancestor});
 value.tracks.a.name='Unsaved edit';ancestor.project.tracks.a.name='Changed ancestor';opened();await saving;
 const saved=await api.readCopy('snapshot');assert.equal(saved.project.tracks.a.name,'Piano');assert.equal(saved.base.project.tracks.a.name,'Piano');
});

const nativeInsert=()=>({id:12,track:'a',chain:'playback',name:'Desktop instrument',plugin_id:'instrument.id',format:'VST3',instrument:true,stock:false,bypassed:false,saved_state:[0,255,4,3],vendor_extension:{version:7,privateState:'opaque'}});
test('native plug-in bytes and opaque metadata survive copy backup and import without mutation',async()=>{
 const original=project();original.plugins=[nativeInsert()];const before=structuredClone(original);const s=storage();const id=await s.api.createCopy({project:original,base:base(before)});
 original.plugins[0].saved_state[0]=33;const copy=await s.api.readCopy(id);assert.deepEqual(copy.project,before);assert.deepEqual(copy.base.project,before);
 copy.project.tracks.a.name='Edited on browser';const text=serializeCopyBackup(copy);const restored=await s.api.readCopy(await s.api.importCopy(text));assert.deepEqual(restored.project.plugins,before.plugins);assert.equal(restored.project.tracks.a.name,'Edited on browser');
});
test('native plug-in placeholder input rejects corrupt state and missing owners',()=>{
 for(const change of [p=>p.plugins.push(nativeInsert()),p=>p.plugins[0].track='missing',p=>p.plugins[0].saved_state=[256],p=>p.plugins[0].saved_state='path/to/plugin',p=>p.plugins[0].format='unknown',p=>p.plugins[0].stock=true,p=>p.plugins[0].id=0]){
  const p=project();p.plugins=[nativeInsert()];change(p);assert.throws(()=>validateCopyProject(p));
 }
});

test('deleted owners retain typed inactive plug-in state for undo and desktop restoration',()=>{const p=project();p.plugins=[{...nativeInsert(),track:'deleted',owner_kind:'midi'}];assert.equal(validateCopyProject(p),p);});
