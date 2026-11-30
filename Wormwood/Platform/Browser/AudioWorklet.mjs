class MirrorOutput extends AudioWorkletProcessor{
 constructor(options){super();this.capacity=options.processorOptions.capacity;this.control=new Int32Array(options.processorOptions.shared,0,4);this.samples=new Float32Array(options.processorOptions.shared,16);}
 process(_inputs,outputs){
  const left=outputs[0][0],right=outputs[0][1];let r=Atomics.load(this.control,0),w=Atomics.load(this.control,1);
  for(let i=0;i<left.length;i++){
   if(r===w){left[i]=0;right[i]=0;Atomics.add(this.control,2,1);}
   else{left[i]=this.samples[r*2];right[i]=this.samples[r*2+1];r=(r+1)%this.capacity;}
  }
  Atomics.store(this.control,0,r);return true;
 }
}
registerProcessor('mirror-output',MirrorOutput);
