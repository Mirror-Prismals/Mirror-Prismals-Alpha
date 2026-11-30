import {BASE_PATH,PROJECT_PATH,SESSION_PROJECT_LIMIT} from './SessionCopies.mjs';

const encode=value=>new TextEncoder().encode(JSON.stringify(value));
const refusal={1:'busy',2:'changed'};
const cancelled=()=>({applied:false,reason:'changed'});

// One checked transfer into the running engine. The shared graphics bridge
// carries bounded chunks only when the worker asks, after frame input.
export function createProjectApply({request,save,timeout=15000}){
 let enabled=false,nextId=0,pending=null;
 function finish(job,result,error){
  if(pending!==job)return;
  clearTimeout(job.timer);
  pending=null;
  request(0);
  if(error)job.reject(error);
  else job.resolve(result);
 }
 return {
  enable(){enabled=true;},
  apply({project,base,expectedRevision,isCurrent=()=>true}){
   if(!enabled||!Number.isSafeInteger(expectedRevision)||expectedRevision<0)
    return Promise.resolve({applied:false,reason:'unsupported'});
   if(pending)return Promise.resolve({applied:false,reason:'busy'});
   if(!isCurrent())return Promise.resolve(cancelled());
   const bytes=encode(project);
   if(bytes.length>SESSION_PROJECT_LIMIT)throw Error('The desktop project exceeds the sync size limit.');
   const baseBytes=encode(base);
   return new Promise((resolve,reject)=>{
    const job={id:++nextId,bytes,baseBytes,expectedRevision,isCurrent,resolve,reject,committed:false,committing:false};
    job.timer=setTimeout(()=>finish(job,{applied:false,reason:'busy'}),timeout);
    pending=job;
    request(job.id);
   });
  },
  read(id,offset,size,shared){
   const job=pending;
   if(job?.id!==id||!job.isCurrent())return -1;
   if(offset===-1&&size===12){
    const header=new DataView(shared.buffer,shared.byteOffset,size);
    header.setUint32(0,job.bytes.length,true);
    header.setBigUint64(4,BigInt(job.expectedRevision),true);
    return size;
   }
   if(!Number.isInteger(offset)||!Number.isInteger(size)||offset<0||size<1
     ||size>shared.length||offset+size>job.bytes.length)return -1;
   shared.set(job.bytes.subarray(offset,offset+size));
   return size;
  },
  async commit(id){
   const job=pending;
   if(job?.id!==id||job.committing||!job.isCurrent())return 1;
   job.committing=true;
   clearTimeout(job.timer);
   try{
    await save([{path:PROJECT_PATH,bytes:job.bytes},{path:BASE_PATH,bytes:job.baseBytes}]);
    job.committed=true;
    return 0;
   }catch(error){job.error=error;return -1;}
  },
  receive({id,status,error}){
   const job=pending;
   if(job?.id!==id)return;
   if(job.error)finish(job,null,job.error);
   else if(status===0&&job.committed)finish(job,{applied:true});
   else if(refusal[status]&&!job.committed)finish(job,{applied:false,reason:refusal[status]});
   else finish(job,null,Error(error||'Mirror could not apply the desktop update.'));
  },
  close(error=Error('Mirror closed before applying the desktop update.')){
   enabled=false;
   if(pending)finish(pending,null,error);
  },
 };
}
