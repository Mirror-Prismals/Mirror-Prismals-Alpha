import test from 'node:test';
import assert from 'node:assert/strict';
import {syncSavedCopy} from './SyncCycle.mjs';
const project=()=>({version:1,tracks:{a:{name:'Track',gain:1}},sources:{},plugins:[]});
function setup(){
 const base=project(),state={copy:{id:'copy',project:structuredClone(base),base:{session_id:'host',revision:3,plugins:[],project:base}},history:{session_id:'host',revision:3},reads:0,checkpoints:0,sends:[],bases:[],current:true};
 const args={sessionId:'host',isCurrent:()=>state.current,readCopy:async()=>{state.reads++;return structuredClone(state.copy);},checkpoint:async()=>{state.checkpoints++;},getHistory:async()=>state.history,send:async value=>{state.sends.push(value);return {ok:true,session_id:'host',revision:4};},persistBase:async(...value)=>{state.bases.push(value);}};
 return {state,args};
}
function dirty(state){state.copy.project.tracks.a.gain=0.5;}
function deferred(){let resolve;const promise=new Promise(done=>{resolve=done;});return {promise,resolve};}
function foreground(){
 const {args,state}=setup();
 state.history.live_editing=true;state.history.revision=4;
 const remote=structuredClone(state.copy.project);remote.tracks.a.name='Desktop edit';
 state.remote={session_id:'host',revision:4,project:remote};state.pulls=0;state.applies=[];
 args.checkpoint=async()=>{state.checkpoints++;return {revision:19};};
 args.followDesktop={isReady:()=>true,read:async()=>{state.pulls++;return state.remote;},apply:async value=>{state.applies.push(value);return {applied:true};}};
 return {args,state};
}

test('unchanged copy checks host without checkpoint or upload and ignores object-key order',async()=>{
 const {state,args}=setup();state.copy.project={plugins:[],sources:{},tracks:{a:{gain:1,name:'Track'}},version:1};
 assert.equal((await syncSavedCopy(args)).status,'synced');assert.equal(state.checkpoints,0);assert.equal(state.sends.length,0);assert.equal(state.bases.length,0);
});
test('dirty copy checkpoints the latest edits and advances only the base',async()=>{
 const {state,args}=setup();dirty(state);args.checkpoint=async()=>{state.checkpoints++;state.copy.project.tracks.a.name='Newest';};
 assert.equal((await syncSavedCopy(args)).status,'synced');assert.equal(state.checkpoints,1);assert.equal(state.sends[0].project.tracks.a.name,'Newest');assert.equal(state.bases[0][1].revision,4);assert.equal(state.copy.base.revision,3);
});
test('host changes pause even when local content is unchanged',async()=>{
 const {state,args}=setup();state.history.revision=4;
 assert.equal((await syncSavedCopy(args)).status,'needs-review');assert.equal(state.checkpoints,0);assert.equal(state.sends.length,0);
});
test('clean browser follows a pinned desktop revision through the guarded local loader',async()=>{
 const {state,args}=foreground();const result=await syncSavedCopy(args);
 assert.equal(result.status,'synced');assert.equal(result.desktopRevision,4);
 assert.equal(state.checkpoints,1);assert.equal(state.pulls,1);assert.equal(state.applies.length,1);
 const apply=state.applies[0];assert.equal(apply.expectedRevision,19);assert.equal(apply.isCurrent(),true);
 assert.deepEqual(apply.base,{session_id:'host',revision:4,plugins:[],project:state.remote.project});
 assert.equal(apply.project.tracks.a.name,'Desktop edit');assert.equal(state.sends.length,0);assert.equal(state.bases.length,0);
});
test('unsupported desktop or browser never loads a project over the running copy',async()=>{
 for(const unsupported of ['host','loader','checkpoint','wasm']){
  const {state,args}=foreground();
  if(unsupported==='host')delete state.history.live_editing;
  if(unsupported==='loader')delete args.followDesktop;
  if(unsupported==='checkpoint')args.checkpoint=async()=>undefined;
  if(unsupported==='wasm')args.followDesktop.apply=async()=>({applied:false,reason:'unsupported'});
  assert.equal((await syncSavedCopy(args)).status,'needs-review');assert.equal(state.applies.length,0);assert.equal(state.sends.length,0);
 }
});
test('foreground host changes wait until the engine starts, and wait while it is busy',async()=>{
 const {state,args}=foreground();args.followDesktop.isReady=()=>false;
 assert.match((await syncSavedCopy(args)).detail,/Start Mirror/);assert.equal(state.pulls,0);
 args.followDesktop.isReady=()=>true;args.followDesktop.apply=async()=>({applied:false,reason:'busy'});
 const busy=await syncSavedCopy(args);assert.equal(busy.status,'waiting');assert.match(busy.detail,/playback or editing/);
 assert.equal(state.bases.length,0);assert.equal(state.sends.length,0);
});
test('existing edits and edits saved during the checkpoint keep both versions',async()=>{
 for(const later of [false,true]){
  const {state,args}=foreground();
  if(later)args.checkpoint=async()=>{dirty(state);return {revision:19};};
  else dirty(state);
  const result=await syncSavedCopy(args);assert.equal(result.status,'needs-review');assert.match(result.detail,/both/);
  assert.equal(state.copy.project.tracks.a.gain,0.5);assert.equal(state.remote.project.tracks.a.name,'Desktop edit');
  assert.equal(state.pulls,0);assert.equal(state.applies.length,0);assert.equal(state.sends.length,0);
 }
});
test('the live engine refuses a newer browser edit even after the last durable checkpoint',async()=>{
 const {state,args}=foreground();
 args.followDesktop.apply=async request=>{assert.equal(request.expectedRevision,19);dirty(state);return {applied:false,reason:'changed'};};
 assert.equal((await syncSavedCopy(args)).status,'needs-review');assert.equal(state.copy.project.tracks.a.gain,0.5);
 assert.equal(state.bases.length,0);assert.equal(state.sends.length,0);
});
test('changed host snapshot or disconnected pairing cannot apply an incoming project',async()=>{
 const {state,args}=foreground();state.remote.revision++;
 assert.equal((await syncSavedCopy(args)).status,'waiting');assert.equal(state.applies.length,0);
 state.remote.revision--;args.followDesktop.read=async()=>{state.current=false;return state.remote;};
 assert.equal((await syncSavedCopy(args)).status,'waiting');assert.equal(state.applies.length,0);
 state.current=true;state.remote.session_id='other';args.followDesktop.read=async()=>state.remote;
 await assert.rejects(syncSavedCopy(args),/invalid project information/);assert.equal(state.applies.length,0);
});
test('an older desktop version never automatically replaces newer browser work',async()=>{
 const {state,args}=foreground();state.history.revision=2;
 const result=await syncSavedCopy(args);assert.equal(result.status,'needs-review');assert.match(result.detail,/earlier version/);
 assert.equal(state.pulls,0);assert.equal(state.applies.length,0);assert.equal(state.sends.length,0);
});
test('disabling before the send prevents mutation',async()=>{
 const {state,args}=setup();dirty(state);args.checkpoint=async()=>{state.current=false;};
 assert.equal((await syncSavedCopy(args)).status,'waiting');assert.equal(state.sends.length,0);
});
test('disabled cycle does not even read storage',async()=>{
 const {state,args}=setup();state.current=false;
 assert.equal((await syncSavedCopy(args)).status,'waiting');assert.equal(state.reads,0);
});
test('late disable still persists the accepted receipt while newer local edits survive',async()=>{
 const {state,args}=setup();dirty(state);const gate=deferred(),started=deferred();
 args.send=async value=>{state.sends.push(value);started.resolve();return gate.promise;};
 const running=syncSavedCopy(args);await started.promise;state.current=false;state.copy.project.tracks.a.gain=0.2;gate.resolve({ok:true,session_id:'host',revision:4});
 assert.equal((await running).status,'synced');assert.equal(state.bases[0][1].project.tracks.a.gain,0.5);assert.equal(state.copy.project.tracks.a.gain,0.2);
});
test('compare-and-swap rejection preserves the base and copy',async()=>{
 const {state,args}=setup();dirty(state);args.send=async()=>({ok:false,error:'Session changed'});
 assert.equal((await syncSavedCopy(args)).status,'needs-review');assert.equal(state.bases.length,0);assert.equal(state.copy.project.tracks.a.gain,0.5);
});
test('a busy foreground host retries without updating the base',async()=>{
 const {state,args}=setup();dirty(state);state.history.live_editing=true;
 const send=args.send;args.send=async()=>({ok:false,retryable:true});
 assert.equal((await syncSavedCopy(args)).status,'waiting');assert.equal(state.bases.length,0);
 args.send=send;assert.equal((await syncSavedCopy(args)).status,'synced');assert.equal(state.bases[0][1].revision,4);
});
test('a different host or wrong commit receipt fails without altering the base',async()=>{
 for(const mismatch of ['copy','host','receipt']){
  const {state,args}=setup();dirty(state);
  if(mismatch==='copy')state.copy.base.session_id='other';
  if(mismatch==='host')state.history.session_id='other';
  if(mismatch==='receipt')args.send=async()=>({ok:true,session_id:'other',revision:4});
  await assert.rejects(syncSavedCopy(args));assert.equal(state.bases.length,0);
 }
});
test('missing ancestor or plugin changes request review instead of stripping work',async()=>{
 for(const change of ['ancestor','plugin']){
  const {state,args}=setup();dirty(state);
  if(change==='ancestor')delete state.copy.base.project;
  else state.copy.project.plugins=[{id:'new'}];
  assert.equal((await syncSavedCopy(args)).status,'needs-review');assert.equal(state.sends.length,0);
 }
});
test('changed sync base during checkpoint is not silently reused',async()=>{
 const {state,args}=setup();dirty(state);args.checkpoint=async()=>{state.copy.base.revision=4;};
 assert.equal((await syncSavedCopy(args)).status,'needs-review');assert.equal(state.sends.length,0);
});
test('checkpoint and receipt storage failures surface for explicit handling',async()=>{
 const first=setup();dirty(first.state);first.args.checkpoint=async()=>{throw Error('Recording active');};
 await assert.rejects(syncSavedCopy(first.args),/Recording active/);assert.equal(first.state.sends.length,0);
 const second=setup();dirty(second.state);second.args.persistBase=async()=>{throw Error('Quota exceeded');};
 await assert.rejects(syncSavedCopy(second.args),/Quota exceeded/);assert.equal(second.state.sends.length,1);
});
test('large dense PCM arrays compare without enumerating sample keys',async()=>{
 const {state,args}=setup();const pcm=Array.from({length:300000},(_,i)=>i/300000);state.copy.project.sources.a={samples:pcm};state.copy.base.project.sources.a={samples:[...pcm]};
 const keys=Object.keys;Object.keys=value=>{if(Array.isArray(value))throw Error('Sample keys must not be allocated');return keys(value);};
 try{assert.equal((await syncSavedCopy(args)).status,'synced');}finally{Object.keys=keys;}
 assert.equal(state.sends.length,0);
});
test('busy recording checkpoint waits, then a later idle cycle sends normally',async()=>{
 const {state,args}=setup();dirty(state);
 args.checkpoint=async()=>{throw Error('Stop recording/export and finish freezing before saving or opening a project');};
 const paused=await syncSavedCopy(args);assert.equal(paused.status,'waiting');assert.match(paused.detail,/Waiting/);assert.equal(state.sends.length,0);assert.equal(state.bases.length,0);
 args.checkpoint=async()=>{};
 assert.equal((await syncSavedCopy(args)).status,'synced');assert.equal(state.sends.length,1);assert.equal(state.bases.length,1);
});
