import {encodeRemoteAudio,decodeRemoteAudio} from './RemoteAudioCodec.mjs';
import {MAX_PLUGIN_BATCH_BLOCKS,MAX_PLUGIN_BATCH_FRAMES} from './RemotePlugin.mjs';

// Opus runs separately on each span. A batch reduces relay round trips
// while preserving the original frame counts and transport clocks.
export function createPluginStream({send,quality='uncompressed',packedPcm=false,encode=encodeRemoteAudio,decode=decodeRemoteAudio}){
 if(!['uncompressed','opus-high','opus-economy'].includes(quality))throw Error('Unknown streaming quality');
 const uncompressed=quality==='uncompressed';

 const measure = globalThis.mirrorPluginTiming;
 async function timed(stage, operation) {
  if (typeof measure !== 'function') return operation();
  const start = performance.now();
  try { return await operation(); }
  finally { measure(stage, performance.now() - start); }
 }
 async function exchange(path, body) {
  return timed('encryptedExchange', () => send(path, body));
 }

 async function pack(body){
  if(!uncompressed&&body.sample_rate!==48000)throw Error('Opus streaming currently requires a 48 kHz session. Choose Uncompressed.');
  const {audio,...metadata}=body;
  const stream=await encode(audio,quality,globalThis,body.sample_rate);
  return {...metadata,audio_stream:stream,stream_quality:quality};
 }

 async function unpack(result,sent){
  if(result?.ok!==true)return result;
  const expected=sent.audio_stream,returned=result.audio_stream;
  if(result.audio!==undefined||returned?.codec!==expected.codec||
     returned?.sample_rate!==expected.sample_rate||returned?.frames!==expected.frames){
   throw Error('Invalid plug-in audio reply');
  }
  const audio=await decode(returned);
  if(audio.length!==expected.frames)throw Error('Incomplete plug-in audio reply');
  const {audio_stream,...reply}=result;
  return {...reply,audio};
 }

 return async(path,body)=>{
  if(path!=='plugin-process'||(uncompressed&&!packedPcm))return send(path,body);
  if(!Object.hasOwn(body,'blocks')){
   const sent=await timed('browserEncode', () => pack(body));
   const result=await exchange(path,sent);
   return timed('browserDecode', () => unpack(result,sent));
  }
  const {blocks,...metadata}=body;
  if(!Array.isArray(blocks)||blocks.length<1||blocks.length>MAX_PLUGIN_BATCH_BLOCKS||
     blocks.some(block=>!Array.isArray(block?.audio)||block.audio.length<1||block.audio.length>2048)||
     blocks.reduce((sum,block)=>sum+block.audio.length,0)>MAX_PLUGIN_BATCH_FRAMES){
   throw Error('Invalid plug-in stream batch');
  }
  const encoded=await timed('browserEncode', () => Promise.all(blocks.map(pack)));
  const result=await exchange(path,{...metadata,blocks:encoded});
  if(result?.ok!==true)return result;
  if(!Array.isArray(result.blocks)||result.blocks.length!==encoded.length){
   throw Error('Invalid plug-in stream batch reply');
  }
  return {...result,blocks:await timed('browserDecode', () => Promise.all(result.blocks.map((block,index)=>unpack(block,encoded[index]))))};
 };
}
