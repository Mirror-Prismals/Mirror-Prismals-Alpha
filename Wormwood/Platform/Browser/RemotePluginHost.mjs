import {contiguousPluginBlocks, createRemotePlugin, MAX_PLUGIN_BATCH_BLOCKS, MAX_PLUGIN_BATCH_FRAMES} from './RemotePlugin.mjs';

// The AudioWorklet consumes prepared output from this control-thread adapter.
export function createRemotePluginHost({send,onState=()=>{},onReset=()=>{}}){
 let binding=null,epoch=0,serial=Date.now()*1024;
 const tracks=new Map();
 const recovery=()=>binding?.internet?'Disconnect and reconnect the desktop host, then enable desktop plug-ins.':'Toggle desktop plug-ins off and on to reconnect.';
 const supportsBatch=()=>binding?.batch===true&&(!binding.internet||binding.streamBatch===true);

 function reset(){
  epoch++;
  onReset();
  for(const entry of tracks.values())entry.client.close();
  tracks.clear();
 }

 function fail(message){
  onState({connected:false,message});
  return {ok:false,connected:false,error:message};
 }

 function packetError(packet){
  if(!packet||typeof packet.track!=='string'||!Array.isArray(packet.clock)||packet.clock.length!==4||!Array.isArray(packet.held)||packet.held.length!==128||packet.held.some(v=>!Number.isFinite(v)||v<0||v>1)||!Array.isArray(packet.audio)||!packet.audio.length||packet.audio.length>2048)return 'Invalid remote plug-in block.';
  if((packet.bend??0)!==0||(packet.tuned||[]).length)return 'Remote plug-ins do not support pitch bends or tuned notes yet.';
  const seq=packet.sequence;
  if(seq!==null&&(!seq||!Number.isSafeInteger(seq.generation)||!Number.isSafeInteger(seq.frame)||seq.frame<0))return 'Invalid playback clock.';
 }

 function blockInput(packet){
  const [bpm,quarters,numerator,denominator]=packet.clock;
  return {audio:packet.audio,held:packet.held,startFrame:packet.start_frame,bpm,quarters,numerator,denominator};
 }

 async function render(packets){
  const all=(reply)=>packets.map(()=>reply);
  if(!binding)return all(fail('Connect the desktop host and enable desktop plug-ins.'));
  for(const packet of packets){
   const error=packetError(packet);
   if(error)return all(fail(error));
  }
  if(packets.length>1){
   if(!supportsBatch())return all(fail('Desktop plug-in batch processing is unavailable.'));
   const frames=packets.reduce((total,packet)=>total+packet.audio.length,0);
   if(frames>MAX_PLUGIN_BATCH_FRAMES||packets.slice(1).some((packet,i)=>!contiguousPluginBlocks(packets[i],packet)))return all(fail('Invalid desktop plug-in batch order.'));
  }
  const packet=packets[0],seq=packet.sequence;
  let entry=tracks.get(packet.track);
  if(entry?.failed)return all(fail(entry.error||('Desktop plug-in is stopped. '+recovery())));
  const discontinuity=!entry||entry.rate!==packet.sample_rate||
   (seq?entry.sourceGeneration!==seq.generation||entry.sourceNext!==seq.frame:entry.timelineNext!==packet.start_frame);
  if(discontinuity){
   if(!entry&&tracks.size>=8)return all(fail('At most eight remote plug-in tracks are supported.'));
   entry?.client.close();
   try{
    entry={
     rate:packet.sample_rate,sourceGeneration:seq?.generation,sourceNext:seq?.frame,timelineNext:packet.start_frame,
     client:createRemotePlugin({send,sessionId:binding.sessionId,revision:binding.revision,track:packet.track,sampleRate:packet.sample_rate,generation:serial++}),
    };
    tracks.set(packet.track,entry);
   }catch{return all(fail('Invalid remote plug-in configuration.'));}
  }
  const expected=epoch;
  const changed=()=>all({ok:false,error:'Desktop connection changed.',connected:false});
  try{
   const result=packets.length===1?[await entry.client.process(blockInput(packet))]:
    await entry.client.processMany(packets.map(blockInput));
   if(epoch!==expected)return changed();
   const last=packets.at(-1);
   entry.sourceNext=last.sequence?last.sequence.frame+last.audio.length:null;
   entry.timelineNext=last.start_frame+last.audio.length;
   onState({connected:true,message:'Desktop plug-ins connected. Processing on your desktop.'});
   return result.map(block=>({ok:true,audio:block.audio}));
  }catch(error){
   if(epoch!==expected)return changed();
   entry.failed=true;
   entry.error='Desktop plug-in stopped: '+String(error.message||'connection failed').slice(0,300)+'. '+recovery();
   return all(fail(entry.error));
  }
 }

 return {
  isEnabled(){return binding!==null;},
  supportsBatch,
  bind(value){reset();binding=value?{...value}:null;},
  disconnect(){reset();binding=null;onState({connected:false,message:'Desktop plug-ins disconnected. Their tracks are silent; other tracks remain local.'});},
  async process(packet){return (await render([packet]))[0];},
  async processMany(packets){
   if(!Array.isArray(packets)||packets.length<2||packets.length>MAX_PLUGIN_BATCH_BLOCKS)throw Error('Invalid desktop plug-in batch.');
   return render(packets);
  },
 };
}
