// Cardinal's unchanged galaxy shaders, with the same HDR passes as native.
// This field is independent of the persistent baked DAW artwork and world image.
const ROOT = 'Procedures/Shaders/SampleGalaxy/';
const ASSETS = 'Procedures/Assets/SampleGalaxy/';
const UNIFORM_BYTES = 1888;
const PARTICLE_BYTES = 56;
const QUAD = new Float32Array([-1,-1, 1,-1, -1,1, -1,1, 1,-1, 1,1]);

export function galaxyTargetSize(size) {
  if (!Array.isArray(size) || size.length !== 2 || size.some(v => !Number.isFinite(v) || v <= 0))
    throw new Error('Sample Galaxy viewport must contain two positive finite values');
  const scale = Math.min(1, 1600 / Math.max(...size));
  return size.map(v => Math.max(2, Math.ceil(v * scale)));
}

export function galaxyUniforms(frame, oldLight, youngLight, time, offset) {
  const data = new Float32Array(UNIFORM_BYTES / 4);
  data.set(oldLight, 68);
  data.set(youngLight, 72);
  data.set([time, frame.camera[0], frame.camera[1], frame.camera[2]], 76);
  data.set([...frame.size, ...offset], 80);
  data.set([frame.camera[3], 1, 1], 84);
  data[91] = 0.62;
  data[95] = 1;
  return data;
}

function particleData(particles) {
  if (!Array.isArray(particles)) throw new Error('Sample Galaxy sample instances are missing');
  const data = new Float32Array(particles.length * 14);
  particles.forEach((p, index) => {
    const values = [...p.position, ...p.color, ...p.style, ...p.detail];
    if (values.length !== 14 || values.some(v => !Number.isFinite(v)))
      throw new Error('Sample Galaxy sample instance must have 14 finite values');
    data.set(values, index * 14);
  });
  return data;
}

async function assetText(loadAsset, path) {
  const value = await loadAsset(path);
  if (typeof value === 'string') return value;
  if (value && typeof value.text === 'function') return value.text();
  return new TextDecoder().decode(value);
}

async function assetBytes(loadAsset, path) {
  const value = await loadAsset(path);
  if (value instanceof ArrayBuffer) return value;
  if (ArrayBuffer.isView(value)) return value.buffer.slice(value.byteOffset, value.byteOffset + value.byteLength);
  if (value && typeof value.arrayBuffer === 'function') return value.arrayBuffer();
  throw new Error(`Sample Galaxy binary asset unavailable: ${path}`);
}

// loadAsset resolves a packaged source/asset path to Response, text or bytes.
export async function createSampleGalaxy(device, format, loadAsset) {
  if (format !== 'bgra8unorm' && format !== 'rgba8unorm')
    throw new Error('Sample Galaxy requires the existing unorm display target');
  const [model, fullscreen, volume, vertex, fragment, composite, bytes, manifestText] = await Promise.all([
    assetText(loadAsset, ROOT + 'SampleGalaxyModel.wgsl'),
    assetText(loadAsset, ROOT + 'SampleGalaxyFullscreen.vert.wgsl'),
    assetText(loadAsset, ROOT + 'SampleGalaxyVolume.frag.wgsl'),
    assetText(loadAsset, ROOT + 'SampleGalaxyParticle.vert.wgsl'),
    assetText(loadAsset, ROOT + 'SampleGalaxyParticle.frag.wgsl'),
    assetText(loadAsset, ROOT + 'SampleGalaxyComposite.frag.wgsl'),
    assetBytes(loadAsset, ASSETS + 'ambient.bin'),
    assetText(loadAsset, ASSETS + 'manifest.json'),
  ]);
  const manifest = JSON.parse(manifestText);
  if (bytes.byteLength !== 42000 * PARTICLE_BYTES)
    throw new Error('Sample Galaxy reference ambient instance asset has the wrong size');
  const oldLight = manifest.old_light, youngLight = manifest.young_light;
  if (![oldLight, youngLight].every(v => Array.isArray(v) && v.length === 3 && v.every(Number.isFinite)))
    throw new Error('Sample Galaxy reference light colors are missing');
  const modules = await Promise.all([fullscreen, model+'\n'+volume, model+'\n'+vertex,
    model+'\n'+fragment, model+'\n'+composite].map(async code => {
      const module = device.createShaderModule({code, label:'Cardinal Sample Galaxy unchanged WGSL'});
      const report = await module.getCompilationInfo();
      const errors = report.messages.filter(m => m.type === 'error');
      if (errors.length) throw new Error(errors.map(m => `${m.lineNum}:${m.linePos} ${m.message}`).join('\n'));
      return module;
    }));
  const uniformEntry = {binding:0,visibility:GPUShaderStage.VERTEX|GPUShaderStage.FRAGMENT,
    buffer:{type:'uniform',minBindingSize:UNIFORM_BYTES}};
  const layout = device.createBindGroupLayout({entries:[uniformEntry]});
  const sampledLayout = device.createBindGroupLayout({entries:[uniformEntry,
    {binding:1,visibility:GPUShaderStage.FRAGMENT,sampler:{type:'filtering'}},
    {binding:2,visibility:GPUShaderStage.FRAGMENT,texture:{sampleType:'float',viewDimension:'2d'}},
  ]});
  const pipelineLayout = device.createPipelineLayout({bindGroupLayouts:[layout]});
  const sampledPipelineLayout = device.createPipelineLayout({bindGroupLayouts:[sampledLayout]});
  const corner = {arrayStride:8,stepMode:'vertex',attributes:[{shaderLocation:0,offset:0,format:'float32x2'}]};
  const instances = {arrayStride:PARTICLE_BYTES,stepMode:'instance',attributes:[
    {shaderLocation:1,offset:0,format:'float32x3'},
    {shaderLocation:2,offset:12,format:'float32x3'},
    {shaderLocation:3,offset:24,format:'float32x4'},
    {shaderLocation:4,offset:40,format:'float32x4'},
  ]};
  const make = (vs, fs, passLayout, passFormat, particles=false, depth=false) => device.createRenderPipelineAsync({
    label:'Cardinal Sample Galaxy light pass',layout:passLayout,
    vertex:{module:modules[vs],entryPoint:'vs_main',buffers:particles?[corner,instances]:[corner]},
    fragment:{module:modules[fs],entryPoint:'fs_main',targets:[{format:passFormat,...(particles?{blend:{
      color:{operation:'add',srcFactor:'src-alpha',dstFactor:'one'},
      alpha:{operation:'add',srcFactor:'one',dstFactor:'one'},
    }}:{})}]},
    primitive:{topology:'triangle-list',frontFace:'ccw',cullMode:'none'},
    ...(depth?{depthStencil:{format:'depth32float',depthWriteEnabled:false,depthCompare:'always'}}:{}),
  });
  const [volumePipeline, copyPipeline, particlePipeline, displayPipeline] = await Promise.all([
    make(0,1,pipelineLayout,'rgba16float'),
    make(0,4,sampledPipelineLayout,'rgba16float'),
    make(2,3,pipelineLayout,'rgba16float',true),
    make(0,4,sampledPipelineLayout,format,false,true),
  ]);
  const buffer = (size, usage) => device.createBuffer({size,usage:usage|GPUBufferUsage.COPY_DST});
  const uniforms = Array.from({length:4},()=>buffer(UNIFORM_BYTES,GPUBufferUsage.UNIFORM));
  const quad = buffer(QUAD.byteLength,GPUBufferUsage.VERTEX);
  const ambient = buffer(bytes.byteLength,GPUBufferUsage.VERTEX);
  device.queue.writeBuffer(quad,0,QUAD);
  device.queue.writeBuffer(ambient,0,bytes);
  const uniformGroup = i => device.createBindGroup({layout,entries:[{binding:0,resource:{buffer:uniforms[i]}}]});
  const volumeGroup = uniformGroup(0), particleGroup = uniformGroup(2);
  const sampler = device.createSampler({addressModeU:'clamp-to-edge',addressModeV:'clamp-to-edge',
    magFilter:'linear',minFilter:'linear',mipmapFilter:'nearest'});
  let samples=null, sampleCapacity=0, sampleCount=0, textures=[], views=[], copyGroup=null, displayGroup=null;
  let dimensions=[0,0], frame=null, disposed=false;
  function resize(size) {
    const next=galaxyTargetSize(size);
    if (dimensions.every((n,i)=>n===next[i])) return;
    textures.forEach(t=>t.destroy());
    textures=[device.createTexture({label:'Sample Galaxy half-resolution volume',size:next.map(n=>Math.floor(n/2)),
      format:'rgba16float',usage:GPUTextureUsage.RENDER_ATTACHMENT|GPUTextureUsage.TEXTURE_BINDING}),
    device.createTexture({label:'Sample Galaxy linear stellar light',size:next,
      format:'rgba16float',usage:GPUTextureUsage.RENDER_ATTACHMENT|GPUTextureUsage.TEXTURE_BINDING})];
    views=textures.map(t=>t.createView());
    const sampledGroup=(i,textureView)=>device.createBindGroup({layout:sampledLayout,entries:[
      {binding:0,resource:{buffer:uniforms[i]}},{binding:1,resource:sampler},{binding:2,resource:textureView},
    ]});
    copyGroup=sampledGroup(1,views[0]);displayGroup=sampledGroup(3,views[1]);dimensions=next;
  }
  function drawQuad(pass,pipeline,group) {
    pass.setPipeline(pipeline);pass.setBindGroup(0,group);pass.setVertexBuffer(0,quad);pass.draw(6);
  }
  function passFor(encoder, view) {
    return encoder.beginRenderPass({colorAttachments:[{view,loadOp:'clear',storeOp:'store',clearValue:[0,0,0,1]}]});
  }
  return {
    update(value) {
      if (disposed) throw new Error('Sample Galaxy renderer is disposed');
      if (!value?.active) {frame=null;return;}
      galaxyTargetSize(value.size);
      if (!Array.isArray(value.camera) || value.camera.length!==4 || value.camera.some(v=>!Number.isFinite(v))
          || !Array.isArray(value.offset) || value.offset.length!==2 || value.offset.some(v=>!Number.isFinite(v)))
        throw new Error('Sample Galaxy camera is invalid');
      frame={...value,size:[...value.size],camera:[...value.camera],offset:[...value.offset]};
      const data=particleData(value.samples??[]);sampleCount=data.length/14;
      if (!samples || data.byteLength>sampleCapacity) {
        samples?.destroy();sampleCapacity=Math.max(PARTICLE_BYTES,data.byteLength);
        samples=buffer(sampleCapacity,GPUBufferUsage.VERTEX);
      }
      if(data.byteLength)device.queue.writeBuffer(samples,0,data);
      resize(frame.size);
    },
    prepare(encoder) {
      if (!frame || disposed) return;
      const time=Number.isFinite(frame.time)?frame.time:performance.now()/1000;
      const modes=[[time,[0,0]],[0,[0,0]],[time,[0,0]],[1,frame.offset]];
      modes.forEach(([time,offset],i)=>device.queue.writeBuffer(uniforms[i],0,galaxyUniforms(frame,oldLight,youngLight,time,offset)));
      const volumePass=passFor(encoder,views[0]);drawQuad(volumePass,volumePipeline,volumeGroup);volumePass.end();
      const lightPass=passFor(encoder,views[1]);drawQuad(lightPass,copyPipeline,copyGroup);
      lightPass.setPipeline(particlePipeline);lightPass.setBindGroup(0,particleGroup);lightPass.setVertexBuffer(0,quad);
      lightPass.setVertexBuffer(1,ambient);lightPass.draw(6,42000);
      if(sampleCount){lightPass.setVertexBuffer(1,samples);lightPass.draw(6,sampleCount);}
      lightPass.end();
    },
    draw(pass,output=null,clip=null) {
      if(!frame||disposed)return;
      if(output&&clip){
        const scale=output.map((n,i)=>n/frame.size[i]);
        const x=Math.max(0,Math.min(output[0],Math.floor(clip[0]*scale[0])));
        const y=Math.max(0,Math.min(output[1],Math.floor(clip[1]*scale[1])));
        const right=Math.max(0,Math.min(output[0],Math.ceil((clip[0]+Math.max(0,clip[2]))*scale[0])));
        const bottom=Math.max(0,Math.min(output[1],Math.ceil((clip[1]+Math.max(0,clip[3]))*scale[1])));
        if(right>x&&bottom>y){pass.setScissorRect(x,y,right-x,bottom-y);drawQuad(pass,displayPipeline,displayGroup);}
        pass.setScissorRect(0,0,output[0],output[1]);
      }else drawQuad(pass,displayPipeline,displayGroup);
    },
    active() {return !!frame&&!disposed;},
    destroy() {if(disposed)return;disposed=true;frame=null;[quad,ambient,samples,...uniforms,...textures].forEach(r=>r?.destroy());},
  };
}
