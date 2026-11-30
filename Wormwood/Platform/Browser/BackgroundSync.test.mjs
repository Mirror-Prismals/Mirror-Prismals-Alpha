import test from 'node:test';
import assert from 'node:assert/strict';
import {createBackgroundSync} from './BackgroundSync.mjs';

const flush = async () => { for(let i=0;i<6;i++) await Promise.resolve(); };
function fixture(tick, options={}) {
 let time=0, id=0; const timers=new Map(), states=[];
 const clock={now:()=>time,setTimeout:(fn,delay)=>{timers.set(++id,{at:time+delay,fn});return id;},clearTimeout:id=>timers.delete(id)};
 const control=createBackgroundSync({tick,onState:state=>states.push(state),clock,events:{},...options});
 return {control,states,timers, async advance(ms) { const target=time+ms;let iterations=0;while(true){await flush();const next=[...timers.entries()].filter(([,v])=>v.at<=target).sort((a,b)=>a[1].at-b[1].at)[0];if(!next)break;if(++iterations>100)throw Error('Unbounded timer loop');time=next[1].at;timers.delete(next[0]);next[1].fn();}time=target;await flush(); }};
}
const pending=()=>{let resolve,reject;const promise=new Promise((yes,no)=>{resolve=yes;reject=no;});return {promise,resolve,reject};};

test('disabled by default and cadence never runs faster than 15 seconds',async()=>{
 let calls=0;const f=fixture(async()=>{calls++;},{interval:1});await f.advance(60000);assert.equal(calls,0);assert.equal(f.control.snapshot().status,'disabled');
 f.control.enable();await f.advance(0);assert.equal(calls,1);assert.equal(f.control.snapshot().status,'synced');await f.advance(14999);assert.equal(calls,1);await f.advance(1);assert.equal(calls,2);f.control.stop();
});
test('no overlapping ticks even if disable and enable happen during a request',async()=>{
 const first=pending();let calls=0, context;const f=fixture(async c=>{calls++;context=c;if(calls===1)return first.promise;});
 f.control.enable();await f.advance(0);assert.equal(calls,1);await f.advance(90000);assert.equal(calls,1);
 f.control.disable();assert.equal(context.isCurrent(),false);assert.equal(context.signal.aborted,true);f.control.enable();await f.advance(0);assert.equal(calls,1);
 first.resolve({status:'needs-review'});await flush();await f.advance(0);assert.equal(calls,2);assert.equal(f.control.snapshot().paused,false);assert.equal(f.control.snapshot().status,'synced');f.control.stop();
});
test('disabling invalidates an awaited tick before it can send and discards its result',async()=>{
 const checkpoint=pending();let sends=0;const f=fixture(async({isCurrent})=>{await checkpoint.promise;if(isCurrent())sends++;return {status:'synced'};});
 f.control.enable();await f.advance(0);f.control.disable();checkpoint.resolve();await flush();await f.advance(100000);assert.equal(sends,0);assert.equal(f.control.snapshot().status,'disabled');assert.equal(f.timers.size,0);
});
test('offline, hidden and busy states suppress work; wake resumes at bounded cadence',async()=>{
 let calls=0, online=false, visible=true,busy=false;const f=fixture(async()=>{calls++;},{online:()=>online,visible:()=>visible,busy:()=>busy});
 f.control.enable();assert.equal(f.control.snapshot().status,'offline');await f.advance(60000);assert.equal(calls,0);
 online=true;f.control.wake();await f.advance(0);assert.equal(calls,1);
 visible=false;f.control.wake();await f.advance(30000);assert.equal(calls,1);
 visible=true;busy=true;f.control.wake();await f.advance(30000);assert.equal(calls,1);
 busy=false;f.control.wake();await f.advance(0);assert.equal(calls,2);f.control.stop();
});
test('going offline invalidates in-flight work and does not resurrect its late success',async()=>{
 let online=true,context;const wait=pending();const f=fixture(async c=>{context=c;await wait.promise;return {status:'synced'};},{online:()=>online});
 f.control.enable();await f.advance(0);online=false;f.control.wake();assert.equal(context.isCurrent(),false);wait.resolve();await flush();assert.equal(f.control.snapshot().status,'offline');assert.equal(f.control.snapshot().lastSyncedAt,null);f.control.stop();
});
test('review and permanent errors pause until explicit retry',async()=>{
 let calls=0;const f=fixture(async()=>{calls++;if(calls===1)return {status:'needs-review',detail:'Changed on desktop'};if(calls===2)throw Error('Sign in again');});
 f.control.enable();await f.advance(0);assert.equal(f.control.snapshot().status,'needs-review');assert.equal(f.control.snapshot().paused,true);await f.advance(60000);f.control.wake();await f.advance(60000);assert.equal(calls,1);
 f.control.retry();await f.advance(0);assert.equal(calls,2);assert.equal(f.control.snapshot().status,'error');await f.advance(60000);assert.equal(calls,2);f.control.retry();await f.advance(0);assert.equal(f.control.snapshot().status,'synced');f.control.stop();
});
test('only explicitly transient errors retry, with bounded backoff and retry count',async()=>{
 let calls=0;const f=fixture(async()=>{calls++;const error=Error('Temporary network failure');error.retryable=true;throw error;});
 f.control.enable();await f.advance(0);assert.equal(calls,1);await f.advance(29999);assert.equal(calls,1);await f.advance(1);assert.equal(calls,2);await f.advance(60000);assert.equal(calls,3);await f.advance(120000);assert.equal(calls,4);assert.equal(f.control.snapshot().status,'error');assert.equal(f.control.snapshot().paused,true);await f.advance(600000);assert.equal(calls,4);f.control.stop();
});
test('stop removes listeners and prevents re-enabling',async()=>{
 const window=new EventTarget(),document=new EventTarget();let calls=0;const f=fixture(async()=>{calls++;},{events:{window,document}});
 f.control.enable();await f.advance(0);f.control.stop();window.dispatchEvent(new Event('online'));document.dispatchEvent(new Event('visibilitychange'));assert.equal(f.control.enable(),false);await f.advance(60000);assert.equal(calls,1);assert.equal(f.timers.size,0);
});
test('invalid callback result pauses rather than creating a retry loop',async()=>{
 const f=fixture(async()=>({status:'upload-arbitrarily'}));f.control.enable();await f.advance(0);assert.equal(f.control.snapshot().status,'error');assert.equal(f.control.snapshot().paused,true);f.control.stop();
});
test('disabling from the syncing state observer prevents starting a tick',async()=>{
 let control,calls=0;const f=fixture(async()=>{calls++;},{onState:state=>{if(state.status==='syncing')control.disable();}});control=f.control;
 control.enable();await f.advance(0);assert.equal(calls,0);assert.equal(control.snapshot().status,'disabled');control.stop();
});
