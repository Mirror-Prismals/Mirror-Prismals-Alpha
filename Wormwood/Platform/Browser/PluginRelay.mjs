// Dedicated audio RPC lane. Never replay a DSP block after a timeout: the
// desktop may already have advanced the plug-in's internal state.
export function createPluginRelay({root,host,epoch,cipher,fetcher=fetch,timeoutMs=8500,maxPending=8}){
 if(!/^[a-f0-9]{32}$/.test(epoch)||!/^[a-f0-9]{32}$/.test(host)||!cipher||typeof cipher.seal!=='function'||typeof cipher.open!=='function'||!Number.isInteger(maxPending)||maxPending<1||maxPending>8||!Number.isFinite(timeoutMs)||timeoutMs<=0||timeoutMs>10000)throw Error('Invalid plug-in relay configuration');
 let sequence=0,closed=false;const pending=new Set();
 return {
  close(){closed=true;for(const controller of pending)controller.abort();pending.clear();},
  async request(operation,body={}){
   if(closed)throw Error('Plug-in relay disconnected. Reconnect before processing.');
   if(!['plugin-process','plugin-capabilities'].includes(operation))throw Error('Unsupported plug-in operation');
   if(pending.size>=maxPending)throw Error('Plug-in relay is full. Reconnect before processing.');
   const controller=new AbortController();pending.add(controller);
   const timer=setTimeout(()=>controller.abort(),timeoutMs),id=Array.from(crypto.getRandomValues(new Uint8Array(16)),b=>b.toString(16).padStart(2,'0')).join('');
   // Allocate before encryption; concurrency cannot reorder sequence assignment.
   const serial=++sequence;
   try{
    const packet=await cipher.seal(host,id,'request',{epoch,sequence:serial,operation,body});
    if(closed||controller.signal.aborted)throw Error('Plug-in relay disconnected');
    const response=await fetcher(root+'/plugin-requests',{method:'POST',credentials:'include',headers:{'Content-Type':'application/json'},body:JSON.stringify({id,epoch,sequence:serial,packet}),signal:controller.signal});
    const reader=response.body?.getReader();if(!reader)throw Error('Missing plug-in reply');
    const chunks=[];let size=0;while(true){const {done,value}=await reader.read();if(done)break;size+=value.length;if(size>512*1024){await reader.cancel();throw Error('Plug-in reply exceeds limit');}chunks.push(value);}
    const bytes=new Uint8Array(size);let offset=0;for(const chunk of chunks){bytes.set(chunk,offset);offset+=chunk.length;}const text=new TextDecoder().decode(bytes);
    let result;try{result=JSON.parse(text);}catch{throw Error('Invalid plug-in relay reply');}
    if(!response.ok)throw Error(result.error||'Plug-in relay unavailable');
    if(closed||controller.signal.aborted)throw Error('Plug-in relay disconnected');
    const answer=await cipher.open(host,id,'response',result.packet);
    if(closed||controller.signal.aborted)throw Error('Plug-in relay disconnected');
    if(answer?.ok!==true)throw Error(typeof answer?.error==='string'?answer.error.slice(0,300):'Desktop plug-in unavailable');
    return answer.value;
   }catch(error){
    // A failed lane invalidates all outstanding blocks. Its sequence is never
    // reused, and reconnect creates fresh native generations upstream.
    const interrupted=controller.signal.aborted;closed=true;for(const other of pending)other.abort();
    throw Error(interrupted?'Plug-in connection interrupted. Reconnect before processing.':String(error.message||'Plug-in relay failed').slice(0,300));
   }finally{clearTimeout(timer);pending.delete(controller);}
  },
 };
}
