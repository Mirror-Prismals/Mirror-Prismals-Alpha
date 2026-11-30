// Control-thread protocol client. AudioWorklet only consumes prepared PCM.
export const MAX_PLUGIN_BATCH_BLOCKS = 4;
export const MAX_PLUGIN_BATCH_FRAMES = 4096;

export function contiguousPluginBlocks(previous, next) {
 if (!previous.sequence || !next.sequence) return false;
 return previous.track === next.track &&
  previous.sample_rate === next.sample_rate &&
  Number.isSafeInteger(previous.sequence.generation) &&
  previous.sequence.generation === next.sequence.generation &&
  Number.isSafeInteger(previous.sequence.frame) &&
  previous.sequence.frame >= 0 &&
  Number.isSafeInteger(next.sequence.frame) &&
  Array.isArray(previous.audio) &&
  previous.sequence.frame + previous.audio.length === next.sequence.frame;
}

export function createRemotePlugin({send,sessionId,revision,track,sampleRate,generation=1}){
 if(typeof send!=='function'||typeof sessionId!=='string'||!sessionId||!Number.isSafeInteger(revision)||revision<0||typeof track!=='string'||!track||track.length>128||!Number.isInteger(sampleRate)||sampleRate<8000||sampleRate>192000||!Number.isSafeInteger(generation)||generation<1)throw Error('Invalid plug-in configuration');
 let next=0,busy=false,failed=false,closed=false;

 function requireAvailable(){
  if(closed||failed)throw Error('Plug-in disconnected; reconnect before processing.');
  if(busy)throw Error('Plug-in block already in flight.');
 }

 function request({audio,midi=[],held,startFrame,bpm=120,quarters=0,numerator=4,denominator=4},sequence){
  if(startFrame===undefined)startFrame=sequence;
  if(!Array.isArray(audio)||!audio.length||audio.length>2048||audio.some(f=>!Array.isArray(f)||f.length!==2||f.some(v=>!Number.isFinite(v)||Math.abs(v)>16)))throw Error('Invalid audio');
  if(!Array.isArray(midi)||midi.length>128||midi.some((e,i)=>!Number.isInteger(e.frame)||e.frame<0||e.frame>=audio.length||!Number.isInteger(e.note)||e.note<0||e.note>127||!Number.isFinite(e.velocity)||e.velocity<0||e.velocity>1||(i&&e.frame<midi[i-1].frame)))throw Error('Invalid MIDI');
  if(!Number.isSafeInteger(startFrame)||startFrame<0||startFrame>sampleRate*86400||!Number.isFinite(bpm)||bpm<1||bpm>1000||!Number.isFinite(quarters)||quarters<0||quarters>1440000||![numerator,denominator].every(n=>Number.isInteger(n)&&n>=1&&n<=64))throw Error('Invalid clock');
  if(held!==undefined&&(!Array.isArray(held)||held.length!==128||held.some(v=>!Number.isFinite(v)||v<0||v>1)||midi.length))throw Error('Invalid held notes');
  return {session_id:sessionId,revision,track,generation,sequence,sample_rate:sampleRate,start_frame:startFrame,bpm,quarters,numerator,denominator,audio:audio.map(f=>[...f]),midi:midi.map(e=>({...e})),...(held?{held:[...held]}:{})};
 }

 function readReply(out,block){
  if(out?.ok===false)throw Error(typeof out.error==='string'?out.error.slice(0,300):'Desktop plug-in unavailable');
  if(out?.ok!==true||out.track!==track||out.generation!==generation||out.sequence!==block.sequence||out.sample_rate!==sampleRate||!Array.isArray(out.audio)||out.audio.length!==block.audio.length||out.audio.some(f=>!Array.isArray(f)||f.length!==2||f.some(v=>!Number.isFinite(v)))||(out.plugin_latency_frames!==null&&(!Number.isSafeInteger(out.plugin_latency_frames)||out.plugin_latency_frames<0)))throw Error('Invalid plug-in response');
  return {audio:out.audio,latencyFrames:out.plugin_latency_frames};
 }

 async function exchange(blocks){
  busy=true;
  try{
   const batch=blocks.length>1;
   const out=await send('plugin-process',batch?{session_id:sessionId,revision,blocks}:blocks[0]);
   if(closed)throw Error('Plug-in closed');
   if(out?.ok===false)throw Error(typeof out.error==='string'?out.error.slice(0,300):'Desktop plug-in unavailable');
   const replies=batch?out?.blocks:[out];
   if(out?.ok!==true||!Array.isArray(replies)||replies.length!==blocks.length)throw Error('Invalid plug-in response');
   const result=blocks.map((block,i)=>readReply(replies[i],block));
   next+=blocks.reduce((total,block)=>total+block.audio.length,0);
   return result;
  }catch(error){failed=true;throw error;}finally{busy=false;}
 }

 return {
  async process(block){
   requireAvailable();
   const [reply]=await exchange([request(block,next)]);
   return reply;
  },
  async processMany(input){
   requireAvailable();
   if(!Array.isArray(input)||input.length<2||input.length>MAX_PLUGIN_BATCH_BLOCKS)throw Error('Invalid plug-in batch');
   let sequence=next;
   const blocks=input.map(block=>{
    const prepared=request(block,sequence);
    sequence+=prepared.audio.length;
    return prepared;
   });
   if(sequence-next>MAX_PLUGIN_BATCH_FRAMES)throw Error('Plug-in batch exceeds frame limit');
   return exchange(blocks);
  },
  close(){closed=true;},get connected(){return !closed&&!failed;},
 };
}
