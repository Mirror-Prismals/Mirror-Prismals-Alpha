import test from 'node:test';
import assert from 'node:assert/strict';
import {pairProject} from './PairProject.mjs';

const session_id='a'.repeat(64);
const main={name:'Mix',plugins:[]};
const copy=(project,revision=1)=>({id:'existing',project,base:{session_id,revision,project:main}});
function setup(saved=null,currentId=null) {
 const created=[];
 let pulls=0;
 const copies={
  async readCopy(id){assert.equal(id,saved?.id);return saved;},
  async listCopies(){return saved?[{id:saved.id,session_id:saved.base.session_id}]:[];},
  async createCopy(value){created.push(value);return 'new-project';},
 };
 return {created,pulls:()=>pulls,options:{
  copies,currentId,head:{session_id,revision:2},isCurrent:()=>true,
  async readDesktop(){pulls++;return {session_id,revision:2,project:main};},
 }};
}

test('first connection opens the desktop project and records its ancestor',async()=>{
 const {options,created,pulls}=setup();
 assert.deepEqual(await pairProject(options),{id:'new-project',desktopChanged:false});
 assert.equal(pulls(),1);
 assert.deepEqual(created[0].base,{session_id,revision:2,project:main,plugins:[]});
});

test('reconnect reuses prior work at the same revision without downloading',async()=>{
 const {options,pulls}=setup(copy({...main,name:'Offline take'},2));
 assert.deepEqual(await pairProject(options),{id:'existing',desktopChanged:false});
 assert.equal(pulls(),0);
});

test('keep unsynced edits when both devices changed',async()=>{
 const {options,pulls}=setup(copy({...main,name:'Offline take'}),'existing');
 assert.deepEqual(await pairProject(options),{id:'existing',desktopChanged:true});
 assert.equal(pulls(),0);
});

test('when only the desktop changed, open a new store and retain the older project',async()=>{
 const saved=copy(main);
 const {options,created}=setup(saved,'existing');
 assert.deepEqual(await pairProject(options),{id:'new-project',desktopChanged:false});
 assert.equal(created.length,1);
 assert.equal(saved.base.revision,1);
});

test('opening the project does not loop if the desktop advances during navigation',async()=>{
 const {options,pulls}=setup(copy(main),'existing');
 assert.deepEqual(await pairProject({...options,resuming:true}),{id:'existing',desktopChanged:true});
 assert.equal(pulls(),0);
});

test('discard an unexpected snapshot or a result after disconnect',async()=>{
 const {options,created}=setup();
 await assert.rejects(pairProject({...options,readDesktop:async()=>({session_id:'b'.repeat(64),revision:2})}),/desktop project changed/);
 let active=true;
 await assert.rejects(pairProject({...options,isCurrent:()=>active,async readDesktop(){active=false;return options.readDesktop();}}),/connection changed/);
 assert.deepEqual(created,[]);
});
