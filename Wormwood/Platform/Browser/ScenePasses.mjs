// Indexed water and plant passes use the game's unmodified WGSL and packed ABIs.
export async function createScenePasses(device,format,materials,loadShader){
 const shader=async(path)=>{
  const module=device.createShaderModule({code:'diagnostic(off, derivative_uniformity);\n'+await loadShader(path)});
  const info=await module.getCompilationInfo();const errors=info.messages.filter(m=>m.type==='error');
  if(errors.length)throw new Error(path+': '+errors.map(m=>m.message).join('\n'));return module;
 };
 const plants=await shader('Procedures/Shaders/vegetation.wgsl');
 const plantLayout={arrayStride:64,attributes:[[0,'float32x3'],[12,'float32x3'],[24,'float32x2'],[32,'float32x3'],[44,'float32x4'],[60,'float32']].map(([offset,format],shaderLocation)=>({offset,format,shaderLocation}))};
 const makePlant=async(shadow)=>device.createRenderPipelineAsync({layout:'auto',vertex:{module:plants,entryPoint:shadow?'vs_shadow':'vs_main',buffers:[plantLayout]},fragment:{module:plants,entryPoint:shadow?'fs_shadow':'fs_main',targets:shadow?[]:[{format}]},primitive:{topology:'triangle-list',cullMode:'none'},depthStencil:{format:'depth32float',depthWriteEnabled:true,depthCompare:'less-equal'}});
 const color=await makePlant(false),shadow=await makePlant(true);
 const buffer=(size,usage)=>device.createBuffer({size:Math.max(4,size),usage:usage|GPUBufferUsage.COPY_DST});
 const vertex=buffer(98304*64,GPUBufferUsage.VERTEX),index=buffer(98304*4,GPUBufferUsage.INDEX),uniform=buffer(192,GPUBufferUsage.UNIFORM);
 const shadowMap=device.createTexture({size:[2048,2048],format:'depth32float',usage:GPUTextureUsage.RENDER_ATTACHMENT|GPUTextureUsage.TEXTURE_BINDING});
 let trees,colorGroup,shadowGroup,plantCount=0;
 const waterShader=await shader('Procedures/Water/Shaders/water.wgsl');
 const compositeShader=await shader('Procedures/Water/Shaders/composite.wgsl');
 const waterPipeline=await device.createRenderPipelineAsync({layout:'auto',vertex:{module:waterShader,entryPoint:'vs_main',buffers:[{arrayStride:96,attributes:Array.from({length:6},(_,shaderLocation)=>({shaderLocation,offset:shaderLocation*16,format:'float32x4'}))}]},fragment:{module:waterShader,entryPoint:'fs_main',targets:[{format:'rgba8unorm'}]},primitive:{topology:'triangle-list',cullMode:'none'},depthStencil:{format:'depth32float',depthWriteEnabled:true,depthCompare:'less-equal'}});
 const composite=await device.createRenderPipelineAsync({layout:'auto',vertex:{module:compositeShader,entryPoint:'vs_main'},fragment:{module:compositeShader,entryPoint:'fs_main',targets:[{format}]},primitive:{topology:'triangle-list'}});
 const sampler=device.createSampler({magFilter:'linear',minFilter:'linear'});
 let water=[],pendingTextures=[];
 function allocateWater(slot,vertices,indices){
  const old=water[slot];if(old&&old.vertices>=vertices&&old.indices>=indices){old.count=indices;return;}
  if(old)for(const k of ['vertex','index','uniform'])old[k].destroy();
  water[slot]={vertices,indices,count:indices,vertex:buffer(vertices*96,GPUBufferUsage.VERTEX),index:buffer(indices*4,GPUBufferUsage.INDEX),uniform:buffer(1312,GPUBufferUsage.UNIFORM)};
 }
 return {
  setWaterCount(count){water.splice(count).forEach(w=>{for(const k of ['vertex','index','uniform'])w[k].destroy();});},
  allocateWater,
  allocateTrees(size){trees?.destroy();trees=buffer(size,GPUBufferUsage.STORAGE);
   colorGroup=device.createBindGroup({layout:color.getBindGroupLayout(0),entries:[{binding:0,resource:{buffer:uniform}},{binding:1,resource:shadowMap.createView()},{binding:2,resource:{buffer:materials}},{binding:3,resource:{buffer:trees}}]});
   shadowGroup=device.createBindGroup({layout:shadow.getBindGroupLayout(0),entries:[{binding:0,resource:{buffer:uniform}},{binding:3,resource:{buffer:trees}}]});
  },
  setPlantCount(count){plantCount=count;},
  upload(op,offset,bytes){
   const target=op===40?trees:op===41?uniform:op===42?vertex:op===43?index:op===30?water[offset]?.vertex:op===31?water[offset]?.index:op===32?water[offset]?.uniform:null;
   const at=op>=30&&op<=32?0:offset;
   if(!target||at+bytes.byteLength>target.size)throw new Error('Indexed scene upload exceeds buffer');
   device.queue.writeBuffer(target,at,bytes);
  },
  plants(commands,output,depth){
   if(!plantCount)return;
   for(const isShadow of [true,false]){
    const pass=commands.beginRenderPass({colorAttachments:isShadow?[]:[{view:output.createView(),loadOp:'load',storeOp:'store'}],depthStencilAttachment:{view:(isShadow?shadowMap:depth).createView(),depthLoadOp:isShadow?'clear':'load',depthClearValue:1,depthStoreOp:'store'}});
    pass.setPipeline(isShadow?shadow:color);pass.setBindGroup(0,isShadow?shadowGroup:colorGroup);pass.setVertexBuffer(0,vertex);pass.setIndexBuffer(index,'uint32');pass.drawIndexed(plantCount);pass.end();
   }
  },
  water(commands,scene,depth,reflection,target){
   if(!water.length)return;
   const layer=device.createTexture({size:[scene.width,scene.height],format:'rgba8unorm',usage:GPUTextureUsage.RENDER_ATTACHMENT|GPUTextureUsage.TEXTURE_BINDING});
   const waterDepth=device.createTexture({size:[scene.width,scene.height],format:'depth32float',usage:GPUTextureUsage.RENDER_ATTACHMENT|GPUTextureUsage.COPY_DST});
   commands.copyTextureToTexture({texture:depth},{texture:waterDepth},[scene.width,scene.height]);
   for(let i=0;i<water.length;i++){
    const w=water[i];if(!w)continue;
    const group=device.createBindGroup({layout:waterPipeline.getBindGroupLayout(0),entries:[{binding:0,resource:{buffer:w.uniform}},{binding:1,resource:sampler},{binding:2,resource:scene.createView()},{binding:3,resource:reflection.createView()},{binding:4,resource:depth.createView()}]});
    const pass=commands.beginRenderPass({colorAttachments:[{view:layer.createView(),loadOp:i?'load':'clear',clearValue:[0,0,0,0],storeOp:'store'}],depthStencilAttachment:{view:waterDepth.createView(),depthLoadOp:'load',depthStoreOp:'store'}});
    pass.setPipeline(waterPipeline);pass.setBindGroup(0,group);pass.setVertexBuffer(0,w.vertex);pass.setIndexBuffer(w.index,'uint32');pass.drawIndexed(w.count);pass.end();
   }
   const group=device.createBindGroup({layout:composite.getBindGroupLayout(0),entries:[{binding:0,resource:sampler},{binding:1,resource:scene.createView()},{binding:2,resource:layer.createView()}]});
   const pass=commands.beginRenderPass({colorAttachments:[{view:target.createView(),loadOp:'clear',storeOp:'store'}]});pass.setPipeline(composite);pass.setBindGroup(0,group);pass.draw(3);pass.end();
   pendingTextures.push(layer,waterDepth);
  },
  submitted(){const textures=pendingTextures;pendingTextures=[];if(textures.length)device.queue.onSubmittedWorkDone().then(()=>textures.forEach(texture=>texture.destroy()));},
  dispose(){for(const item of [vertex,index,uniform,trees,shadowMap,...pendingTextures])item?.destroy();for(const w of water)for(const k of ['vertex','index','uniform'])w[k].destroy();water=[];pendingTextures=[];},
  get hasWater(){return water.length>0;}
 };
}
