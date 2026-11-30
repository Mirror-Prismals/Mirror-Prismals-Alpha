// Preview1 clock subscriptions used by std::thread::sleep on the game worker.
// The packaged shim omits nevents and reads flags inside the precision field.
// Keep the ABI fix here rather than modifying vendored dependencies.
export function clockPoll(memory,{now=id=>id===0?BigInt(Date.now())*1000000n:BigInt(Math.round(performance.now()*1000000)),wait}={}){
 const sleeper=wait?null:new Int32Array(new SharedArrayBuffer(4));
 const sleep=wait??(milliseconds=>Atomics.wait(sleeper,0,0,milliseconds));
 return (input,output,count,nevents)=>{
  if(count!==1)return count===0?28:58;
  const bytes=memory().buffer;
  if(input<0||input+48>bytes.byteLength||output<0||output+32>bytes.byteLength||nevents<0||nevents+4>bytes.byteLength)return 21;
  const view=new DataView(bytes),type=view.getUint8(input+8),clock=view.getUint32(input+16,true);
  if(type!==0)return 58;if(clock!==0&&clock!==1)return 28;
  const timeout=view.getBigUint64(input+24,true),flags=view.getUint16(input+40,true);
  if(flags&~1)return 28;
  const deadline=(flags&1)?timeout:now(clock)+timeout;
  for(let remaining=deadline-now(clock);remaining>0n;remaining=deadline-now(clock))sleep(Math.min(Number(remaining)/1000000,60000));
  new Uint8Array(bytes,output,32).fill(0);
  view.setBigUint64(output,view.getBigUint64(input,true),true);
  view.setUint8(output+10,0);view.setUint32(nevents,1,true);
  return 0;
 };
}
