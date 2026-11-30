// A bounded shared PCM queue. The AudioWorklet only consumes prepared samples.
export async function createAudioHost({preparationFrames=()=>128}={}){
 const context=new AudioContext({latencyHint:'interactive'});
 await context.audioWorklet.addModule(new URL('./AudioWorklet.mjs',import.meta.url));
 const capacity=32768,shared=new SharedArrayBuffer(16+capacity*2*4);
 const control=new Int32Array(shared,0,4),samples=new Float32Array(shared,16);
 const node=new AudioWorkletNode(context,'mirror-output',{numberOfInputs:0,numberOfOutputs:1,outputChannelCount:[2],processorOptions:{shared,capacity}});
 node.connect(context.destination);await context.resume();
 const stats={frames:0,peak:0};
 return {context,shared,stats,setLocalMuted(muted){node.disconnect();if(!muted)node.connect(context.destination);},request(op){
  if(op===0)return context.sampleRate;
  if(op===1){const used=(Atomics.load(control,1)-Atomics.load(control,0)+capacity)%capacity;return Math.max(0,8192-used);}
  if(op===2){Atomics.store(control,0,Atomics.load(control,1));return 0;}
  // Producer batching is independent of the AudioWorklet's device quantum.
  // Only the opt-in desktop processing path requests larger prepared blocks.
  if(op===3)return preparationFrames()===1024?1024:128;
  throw new Error('Unknown browser audio operation');
 },write(bytes,frames){
  if(frames*8!==bytes.byteLength)throw new Error('Invalid stereo PCM block');
  const data=new Float32Array(bytes.buffer,bytes.byteOffset,frames*2);
  for(const sample of data){if(!Number.isFinite(sample))throw new Error("Nonfinite PCM");stats.peak=Math.max(stats.peak,Math.abs(sample));}
  stats.frames+=frames;
  let w=Atomics.load(control,1);const r=Atomics.load(control,0);
  if(capacity-1-(w-r+capacity)%capacity<frames)return -1;
  for(let i=0;i<frames;i++){samples[w*2]=data[i];samples[w*2+1]=data[frames+i];w=(w+1)%capacity;}
  Atomics.store(control,1,w);return 0;
 }};
}
