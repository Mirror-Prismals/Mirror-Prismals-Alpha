import test from 'node:test';
import assert from 'node:assert/strict';
import {createProjectApply} from './ProjectApply.mjs';
import {BASE_PATH,PROJECT_PATH} from './SessionCopies.mjs';

const project={version:1,tracks:{kick:{name:'Kick'}}};
const base={revision:4,project};
const options={project,base,expectedRevision:9};
const decode=bytes=>JSON.parse(new TextDecoder().decode(bytes));
function setup(save=async()=>{}){
 let id=0;
 const apply=createProjectApply({request:value=>{id=value;},save});
 return {apply,id:()=>id};
}

test('apply confirms the engine received a single ordered save of the project and ancestor',async()=>{
 let finishSave;
 const {apply,id}=setup(files=>{
  assert.deepEqual(files.map(file=>file.path),[PROJECT_PATH,BASE_PATH]);
  assert.deepEqual(files.map(file=>decode(file.bytes)),[project,base]);
  return new Promise(resolve=>{finishSave=resolve;});
 });
 apply.enable();
 const result=apply.apply(options);
 let done=false;result.then(()=>{done=true;});
 const request=id(),shared=new Uint8Array(256);
 assert.equal(apply.read(request,-1,12,shared),12);
 const info=new DataView(shared.buffer);
 assert.equal(info.getBigUint64(4,true),9n);
 const size=info.getUint32(0,true);
 assert.equal(apply.read(request,0,size,shared),size);
 assert.deepEqual(decode(shared.subarray(0,size)),project);
 assert.equal(apply.read(request,1,size,shared),-1);
 const commit=apply.commit(request);
 assert.equal(done,false);
 finishSave();assert.equal(await commit,0);
 assert.equal(done,false);
 apply.receive({id:request,status:0});
 assert.deepEqual(await result,{applied:true});assert.equal(id(),0);
});

test('old engines and busy, changed and disconnected projects preserve their saves',async()=>{
 const {apply,id}=setup(()=>assert.fail('a refused project must not be written'));
 assert.deepEqual(await apply.apply(options),{applied:false,reason:'unsupported'});
 apply.enable();
 for(const [status,reason] of [[1,'busy'],[2,'changed']]){
  const result=apply.apply(options);
  apply.receive({id:id(),status});
  assert.deepEqual(await result,{applied:false,reason});
 }
 let connected=true;
 const result=apply.apply({...options,isCurrent:()=>connected});
 connected=false;
 assert.equal(await apply.commit(id()),1);
 apply.receive({id:id(),status:2});
 assert.deepEqual(await result,{applied:false,reason:'changed'});
});

test('failed storage rejects and does not acknowledge the project', async()=>{
 const {apply,id}=setup(()=>Promise.reject(Error('Quota exceeded')));
 apply.enable();
 const result=apply.apply(options);
 const failed=assert.rejects(result,/Quota exceeded/);
 assert.equal(await apply.commit(id()),-1);
 apply.receive({id:id(),status:3});
 await failed;
 assert.equal(id(),0);
});
