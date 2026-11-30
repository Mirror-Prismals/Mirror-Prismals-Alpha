import {createRemotePlugin} from './RemotePlugin.mjs';
// Producer/consumer boundary for a single remote insert. The device callback
// only takes already prepared PCM; networking runs on the control thread.
export function createRemotePluginQueue({maxBlocks=8,onState=()=>{},...config}){
 if(!Number.isInteger(maxBlocks)||maxBlocks<1||maxBlocks>32)throw Error('Invalid queue bound');
 const plugin=createRemotePlugin(config),pending=[],ready=[];let working=false,closed=false,epoch=0,state='ready';
 function status(value){state=value;onState(value);}
 async function pump(){if(working||closed)return;working=true;const current=epoch;try{while(pending.length&&!closed){const input=pending.shift();const result=await plugin.process(input);if(closed||epoch!==current)return;ready.push(result);status('ready');}}catch{pending.length=0;ready.length=0;plugin.close();status('disconnected');}finally{working=false;}}
 return {
  submit(block){if(closed||state==='disconnected')return false;if(pending.length+ready.length+(working?1:0)>=maxBlocks){pending.length=0;ready.length=0;plugin.close();closed=true;epoch++;status('overloaded');return false;}
   // Snapshot producer buffers before returning; callers may reuse theirs.
   pending.push({...block,audio:block.audio.map(f=>[...f]),midi:(block.midi||[]).map(e=>({...e}))});void pump();return true;},
  take(){return ready.shift()||null;},
  close(){closed=true;epoch++;pending.length=0;ready.length=0;plugin.close();status('disconnected');},
  get state(){return state;},
 };
}
