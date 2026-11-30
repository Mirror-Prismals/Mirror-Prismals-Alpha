import {createPluginRelay} from './PluginRelay.mjs';
const text=new TextEncoder();
const hex=bytes=>Array.from(bytes,b=>b.toString(16).padStart(2,'0')).join('');
const unhex=value=>Uint8Array.from(value.match(/../g),pair=>parseInt(pair,16));
const base64=bytes=>{let s='';for(let i=0;i<bytes.length;i+=32768)s+=String.fromCharCode(...bytes.subarray(i,i+32768));return btoa(s);};
const from64=value=>Uint8Array.from(atob(value),c=>c.charCodeAt(0));
const aad=(host,id,direction)=>text.encode(`mirror-sync-v1\n${host}\n${id}\n${direction}`);
export const SYNC_CHUNK_BYTES=512*1024;
export const SYNC_TRANSFER_BYTES=72*1024*1024;
const digest=async bytes=>hex(new Uint8Array(await crypto.subtle.digest('SHA-256',bytes)));
const transferId=()=>hex(crypto.getRandomValues(new Uint8Array(16)));
export function parsePairingLink(value){
 const url=new URL(value),params=new URLSearchParams(url.hash.slice(1));
 if(url.origin!=='https://mirror.prismals.net'||url.pathname!=='/')throw Error('Use the pairing link shown by Mirror desktop');
 const host=params.get('host'),claim=params.get('claim'),key=params.get('key');
 if(!/^[a-f0-9]{32}$/.test(host)||!/^[a-f0-9]{64}$/.test(claim)||!/^[a-f0-9]{64}$/.test(key))throw Error('Invalid pairing link');
 return {host,claim,key};
}
export async function relayCipher(keyHex){
 if(!/^[a-f0-9]{64}$/.test(keyHex))throw Error('Invalid encryption key');
 const key=await crypto.subtle.importKey('raw',unhex(keyHex),'AES-GCM',false,['encrypt','decrypt']);
 return {
  async seal(host,id,direction,value){const plain=text.encode(JSON.stringify(value));if(plain.length>1400000)throw Error('This session is too large for the current remote-sync preview');const nonce=crypto.getRandomValues(new Uint8Array(12)),sealed=new Uint8Array(await crypto.subtle.encrypt({name:'AES-GCM',iv:nonce,additionalData:aad(host,id,direction)},key,plain));const packet=new Uint8Array(12+sealed.length);packet.set(nonce);packet.set(sealed,12);return base64(packet);},
  async open(host,id,direction,packet){if(typeof packet!=='string'||packet.length>2*1024*1024)throw Error('Invalid encrypted reply');const bytes=from64(packet);if(bytes.length<28)throw Error('Invalid encrypted reply');const plain=await crypto.subtle.decrypt({name:'AES-GCM',iv:bytes.subarray(0,12),additionalData:aad(host,id,direction)},key,bytes.subarray(12));return JSON.parse(new TextDecoder().decode(plain));}
 };
}
export async function connectRelay(value,{origin='https://api.prismals.net',fetcher=fetch}={}){
 const pairing=parsePairingLink(value),cipher=await relayCipher(pairing.key),root=origin+'/api/sync/hosts/'+pairing.host;
 async function call(path,body,method=body?'POST':'GET'){
  for(let attempt=0;attempt<3;attempt++){
   let response,result;
   try{response=await fetcher(root+path,{method,credentials:'include',headers:body?{'Content-Type':'application/json'}:{},body:body?JSON.stringify(body):undefined,signal:AbortSignal.timeout(12000)});result=await response.json();}
   catch(error){if(attempt===2)throw error;await new Promise(resolve=>setTimeout(resolve,350*(attempt+1)));continue;}
   if(!response.ok){if(response.status>=500&&attempt<2){await new Promise(resolve=>setTimeout(resolve,350));continue;}throw Error(result.error||'Sync request failed');}
   return {status:response.status,result};
  }
 }
 const claimed=await call('/claim',{claim:pairing.claim});
 const pluginRelay=claimed.result.pluginRelay===true?createPluginRelay({root,host:pairing.host,epoch:claimed.result.pluginEpoch,cipher,fetcher}):null;
 async function rpc(operation,body){
  const id=transferId(),packet=await cipher.seal(pairing.host,id,'request',{operation,body});
  await call('/requests',{id,packet});
  const deadline=Date.now()+90000;
  while(Date.now()<deadline){const {status,result}=await call('/requests/'+id);if(status===200){const reply=await cipher.open(pairing.host,id,'response',result.packet);await call('/requests/'+id,undefined,'DELETE');if(!reply.ok)throw Error(reply.error||'Desktop rejected the request');return reply.value;}await new Promise(resolve=>setTimeout(resolve,250));}
  throw Error('Host did not reply. Refresh history before retrying an edit.');
 }
 return {close(){pluginRelay?.close();},async request(path,body,{onProgress=()=>{}}={}){
  if(path==='plugin-process'||path==='plugin-capabilities'){
   if(!pluginRelay)throw Error('Internet plug-ins are not enabled for this host and account.');
   return pluginRelay.request(path,body);
  }
  if(path==='history')return rpc('history');
  if(path==='session'){
   const info=await rpc('download-start');
   if(!/^[a-f0-9]{32}$/.test(info.transfer)||!Number.isSafeInteger(info.size)||info.size<2||info.size>SYNC_TRANSFER_BYTES||info.chunks!==Math.ceil(info.size/SYNC_CHUNK_BYTES)||!/^[a-f0-9]{64}$/.test(info.digest))throw Error('Invalid download manifest');
   const bytes=new Uint8Array(info.size);
   try{
    onProgress('Downloading project',0,info.size);
    for(let index=0;index<info.chunks;index++){
     const part=await rpc('download-chunk',{transfer:info.transfer,index});
     if(part.index!==index||typeof part.data!=='string'||part.data.length>Math.ceil(SYNC_CHUNK_BYTES/3)*4)throw Error('Invalid download chunk');
     const data=from64(part.data),expected=Math.min(SYNC_CHUNK_BYTES,info.size-index*SYNC_CHUNK_BYTES);
     if(data.length!==expected)throw Error('Incomplete download chunk');bytes.set(data,index*SYNC_CHUNK_BYTES);onProgress('Downloading project',Math.min(info.size,(index+1)*SYNC_CHUNK_BYTES),info.size);
    }
    if(await digest(bytes)!==info.digest)throw Error('Download failed its integrity check');
    return JSON.parse(new TextDecoder().decode(bytes));
   }finally{try{await rpc('download-release',{transfer:info.transfer});}catch{}}
  }
  if(path==='session-update'){
   const bytes=text.encode(JSON.stringify(body));if(bytes.length>SYNC_TRANSFER_BYTES)throw Error('Session exceeds the 72 MiB transfer limit');
   const transfer=transferId();await rpc('upload-start',{transfer,size:bytes.length,digest:await digest(bytes)});
   try{
    onProgress('Uploading project',0,bytes.length);
    for(let index=0;index<Math.ceil(bytes.length/SYNC_CHUNK_BYTES);index++){await rpc('upload-chunk',{transfer,index,data:base64(bytes.subarray(index*SYNC_CHUNK_BYTES,(index+1)*SYNC_CHUNK_BYTES))});onProgress('Uploading project',Math.min(bytes.length,(index+1)*SYNC_CHUNK_BYTES),bytes.length);}
    return await rpc('upload-finish',{transfer});
   }catch(error){try{await rpc('upload-cancel',{transfer});}catch{}throw error;}
  }
  throw Error('Unsupported sync operation');
 }};
}
