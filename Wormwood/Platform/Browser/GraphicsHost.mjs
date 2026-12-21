import {Overlays} from './Overlays.mjs';
import {createScenePasses} from './ScenePasses.mjs';
import { BrowserInput } from './Input.mjs';
import { PauseSurface } from './PauseSurface.mjs';
import { createSampleGalaxy } from './SampleGalaxy.mjs';
// Browser device connection for the existing game. No application/UI lives here.
const MAX_TRIANGLES = 262144;
const SCENE_BYTES = MAX_TRIANGLES * 24 * 4;
const MAX_REPLY = 1024 * 1024;

// Observational counterpart of the native window's viewport query. Physical
// canvas pixels and logical CSS pixels must remain separate at non-unit DPR.
export function viewportSnapshot(canvas) {
  return {width:canvas.width,height:canvas.height,
    logical_width:canvas.clientWidth,logical_height:canvas.clientHeight,
    keys:[false,false,false],drawn:false,closed:false};
}

export function interleaveTriangles(input) {
  if (!(input instanceof Float32Array) || input.length % 24 || input.length / 24 > MAX_TRIANGLES)
    throw new Error('Invalid game triangle packet');
  const out = new Float32Array(input.length);
  for (let i = 0; i < input.length; i += 24) {
    for (let v = 0; v < 3; v++) {
      for (let k = 0; k < 4; k++) {
        const p = input[i + v * 4 + k], d = input[i + 12 + v * 4 + k];
        if (!Number.isFinite(p) || !Number.isFinite(d)) throw new Error('Nonfinite game triangle');
        out[i + v * 8 + k] = p;
        out[i + v * 8 + 4 + k] = d;
      }
    }
  }
  return out;
}

// Device acquisition is asynchronous and must finish before the Rust Host starts.
// shaderSource must be the unchanged Procedures/Shaders/triangle.wgsl asset.
export async function createGraphicsHost({ canvas, memory, shaderSource, standalone = false, textureBytes = 128 * 1024 * 1024 }) {
  if (!navigator.gpu) throw new Error('WebGPU is unavailable');
  if (!Number.isSafeInteger(textureBytes) || textureBytes < 12 || textureBytes % 4)
    throw new Error('Invalid scene material capacity');
  const adapter = await navigator.gpu.requestAdapter();
  if (!adapter) throw new Error('No WebGPU adapter');
  const required = Math.max(SCENE_BYTES, textureBytes);
  if (adapter.limits.maxStorageBufferBindingSize < required || adapter.limits.maxBufferSize < required)
    throw new Error('WebGPU adapter cannot hold the game scene buffers');
  const device = await adapter.requestDevice({ requiredLimits: {
    maxStorageBufferBindingSize: required, maxBufferSize: required, maxStorageBuffersPerShaderStage: 7,
  }});
  let failure = null, closed = false, ready = false, dirty = true, depth = null;
  device.lost.then(info => { failure = `WebGPU device lost: ${info.message}`; });
  device.addEventListener('uncapturederror', event => { failure = event.error.message; });
  const context = canvas.getContext('webgpu');
  if (!context) { device.destroy(); throw new Error('Canvas WebGPU context unavailable'); }
  const format = navigator.gpu.getPreferredCanvasFormat();
  const module = device.createShaderModule({ label: 'Mirror existing scene shader', code: "diagnostic(off, derivative_uniformity);\n"+shaderSource });
  const compilation = await module.getCompilationInfo();
  const errors = compilation.messages.filter(m => m.type === 'error');
  if (errors.length) { device.destroy(); throw new Error(errors.map(m => `${m.lineNum}:${m.linePos} ${m.message}`).join('\n')); }
  const pipeline = await device.createRenderPipelineAsync({
    label: 'Mirror existing scene pipeline', layout: 'auto',
    vertex: { module, entryPoint: 'vs_main' },
    fragment: { module, entryPoint: 'fs_main', targets: [{ format, blend: {
      color: { operation: 'add', srcFactor: 'src-alpha', dstFactor: 'one-minus-src-alpha' },
      alpha: { operation: 'add', srcFactor: 'one', dstFactor: 'one-minus-src-alpha' },
    }}] },
    primitive: { topology: 'triangle-list', frontFace: 'ccw', cullMode: 'none' },
    depthStencil: { format: 'depth32float', depthWriteEnabled: true, depthCompare: 'less' },
  });
  const geometry = device.createBuffer({ size: SCENE_BYTES, usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST });
  let materials,sceneMaterials,sceneGroup,group,workstation=false,baked=null,backdrop=false,worldImage=null;
  let worldDirty=true;
  let retainedImage=null,scenePasses=null,reflectionImage=null,reflectionCount=0,reflectionGeometry=null;
  let materialCapacity=0;
  const input = new BrowserInput(canvas);
  const overlays=new Overlays(canvas);
  const spans = [new Float32Array(), new Float32Array(), new Float32Array()];
  const pause=new PauseSurface(canvas);
  let count = 0, width = 0, height = 0, reply = new Uint8Array();
  const encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', { fatal: true });
  const buffer = () => {
    const value = typeof memory === 'function' ? memory() : memory;
    if (!(value instanceof WebAssembly.Memory)) throw new Error('Game WebAssembly memory is not attached');
    return value.buffer;
  };
  function bytes(ptr, length) {
    if (!Number.isSafeInteger(ptr) || !Number.isSafeInteger(length) || ptr < 0 || length < 0 || ptr + length > buffer().byteLength)
      throw new Error('Game memory range is invalid');
    return new Uint8Array(buffer(), ptr, length);
  }
  function resize() {
    const w = Math.max(1, canvas.width), h = Math.max(1, canvas.height);
    if (w === width && h === height) return;
    if (w > device.limits.maxTextureDimension2D || h > device.limits.maxTextureDimension2D)
      throw new Error('Canvas exceeds GPU dimensions');
    depth?.destroy(); width = w; height = h;
    context.configure({ device, format, alphaMode: 'opaque', usage:GPUTextureUsage.RENDER_ATTACHMENT|GPUTextureUsage.COPY_DST });
    depth = device.createTexture({ size: [w, h], format: 'depth32float', usage: GPUTextureUsage.RENDER_ATTACHMENT|GPUTextureUsage.TEXTURE_BINDING|GPUTextureUsage.COPY_SRC });
    dirty = true;worldDirty=true;
  }
  function allocateMaterials(size) {
    if(materials!==sceneMaterials)materials?.destroy(); materialCapacity=size;
    materials=device.createBuffer({size,usage:GPUBufferUsage.STORAGE|GPUBufferUsage.COPY_DST});
    group=device.createBindGroup({layout:pipeline.getBindGroupLayout(0),entries:[
      {binding:0,resource:{buffer:geometry}},{binding:1,resource:{buffer:materials}},
    ]});
  }
  async function makeBaked(value) {
    const mod=device.createShaderModule({code:"diagnostic(off, derivative_uniformity);\n"+value.shader,label:'Existing baked DAW compositor'});
    const messages=await mod.getCompilationInfo();
    const errors=messages.messages.filter(m=>m.type==='error');
    if(errors.length)throw new Error(errors.map(m=>`${m.lineNum}: ${m.message}`).join('\n'));
    const images=device.createBuffer({size:value.image_bytes,usage:GPUBufferUsage.STORAGE|GPUBufferUsage.COPY_DST});
    const auxiliary=device.createBuffer({size:value.aux_bytes,usage:GPUBufferUsage.STORAGE|GPUBufferUsage.COPY_DST});
    const film=device.createBuffer({size:value.film_bytes,usage:GPUBufferUsage.STORAGE|GPUBufferUsage.COPY_DST});
    const metadata=device.createBuffer({size:value.metadata_bytes,usage:GPUBufferUsage.STORAGE|GPUBufferUsage.COPY_DST});
    const camera=device.createBuffer({size:512*288*4,usage:GPUBufferUsage.STORAGE|GPUBufferUsage.COPY_DST});
    const buffers=[geometry,materials,images,metadata,auxiliary,camera,film];
    const layout=device.createBindGroupLayout({entries:buffers.map((buffer,binding)=>({binding,visibility:GPUShaderStage.VERTEX|GPUShaderStage.FRAGMENT,buffer:{type:'read-only-storage'}}))});
    const pipelineLayout=device.createPipelineLayout({bindGroupLayouts:[layout]});
    const binding=device.createBindGroup({layout,entries:buffers.map((buffer,binding)=>({binding,resource:{buffer}}))});
    const make=(vertex,fragment)=>device.createRenderPipelineAsync({layout:pipelineLayout,
      vertex:{module:mod,entryPoint:vertex},fragment:{module:mod,entryPoint:fragment,targets:[{format,blend:{
       color:{operation:'add',srcFactor:'one',dstFactor:'one-minus-src-alpha'},alpha:{operation:'add',srcFactor:'one',dstFactor:'one-minus-src-alpha'}}}]},
      primitive:{topology:'triangle-list',cullMode:'none'},depthStencil:{format:'depth32float',depthWriteEnabled:true,depthCompare:'less-equal'}});
    const [render,overlay,background]=await Promise.all([
      make('vs_baked','fs_baked'),
      make('vs_baked_overlay','fs_baked_overlay'),
      make('vs_baked_overlay','fs_baked_backdrop'),
    ]);
    const galaxy=await createSampleGalaxy(device,format,async path=>{
      const response=await fetch(new URL('./assets/'+path,import.meta.url));if(!response.ok)throw new Error(`Sample Galaxy asset ${path}: ${response.status}`);return response;
    });
    baked={images,auxiliary,metadata,camera,film,binding,render,overlay,background,galaxy,sprites:0,plain:false};
  }
  async function request(op, value) {
    if (failure) throw new Error(failure);
    if (closed && op !== 15 && op !== 0) throw new Error('Graphics session is closed');
    switch (op) {
      case 32: return viewportSnapshot(canvas);
      case 0:
        if(value.backend!=='WebGPU'||!Number.isSafeInteger(value.texture_bytes)||value.texture_bytes>textureBytes)throw new Error('Browser scene configuration mismatch');
        await device.queue.onSubmittedWorkDone();
        baked?.galaxy?.destroy();
        if(baked)for(const key of ['images','auxiliary','metadata','camera','film'])baked[key].destroy();
        if(!value.workstation){scenePasses?.dispose();if(sceneMaterials&&sceneMaterials!==materials)sceneMaterials.destroy();}
        workstation=!!value.workstation;closed=false;baked=null;
        allocateMaterials(value.texture_bytes);
        spans.forEach((_,i)=>spans[i]=new Float32Array()); count=0;
        if(!workstation){sceneMaterials=materials;sceneGroup=group;overlays.clear();scenePasses=await createScenePasses(device,format,materials,async path=>{
          const response=await fetch(new URL('./assets/'+path,import.meta.url));if(!response.ok)throw new Error(path);return response.text();
        });
        }
        ready = true; dirty=true;worldDirty=true;resize();
        return { backend: 'WebGPU', prepared: true, width, height, texture_bytes:value.texture_bytes };
      case 1: document.title = String(value.title); return {};
      case 2: input.setPointerMode(value.pointer); return {};
      case 3: {
        const data = Uint8Array.from(value.bytes);
        if (data.length !== textureBytes) throw new Error('Scene material packet size mismatch');
        device.queue.writeBuffer(materials, 0, data); dirty = true; return {};
      }
      case 6: backdrop=!!value.enabled; return {changed:true};
      case 7: if(!worldImage)throw new Error('No retained world image');return {};
      case 13: return {};
      case 14: return {};
      case 20: await makeBaked(value);return {};
      case 21: if(!baked)throw new Error('Baked compositor not initialized');Object.assign(baked,value);baked.galaxy.update(value.sample_galaxy);dirty=true;return {};
      case 8: scenePasses?.setWaterCount(value.count);return {};
      case 30: scenePasses.allocateWater(value.slot,value.vertices,value.indices);return {};
      case 31: scenePasses.allocateTrees(value.tree_bytes);return {};
      case 9: scenePasses?.setPlantCount(value.present?value.indices:0);return {};
      case 10: {
        if (!ready) throw new Error('Game graphics session not prepared');
        if (value.capture) throw new Error('Browser frame capture is not connected');
        resize();
        const controls = input.sample();
        controls.pause_events=pause.take();
        if (!dirty && !value.force) return { ...controls, workstation, sprites:baked?.sprites??0, drawn: false, closed, width, height, aspect: width / height,logical_width:canvas.clientWidth,logical_height:canvas.clientHeight };
        const commands = device.createCommandEncoder();
        const clearValue = value.shader === 'planet_surface' ? [0.48, 0.62, 0.72, 1] : [0.035, 0.045, 0.065, 1];
        const screen=context.getCurrentTexture();
        const target=(old)=>{if(old&&(old.width!==width||old.height!==height)){old.destroy();old=null;}return old??device.createTexture({size:[width,height],format,usage:GPUTextureUsage.RENDER_ATTACHMENT|GPUTextureUsage.COPY_SRC|GPUTextureUsage.COPY_DST|GPUTextureUsage.TEXTURE_BINDING});};
        retainedImage=target(retainedImage);worldImage=target(worldImage);reflectionImage=target(reflectionImage);
        const attachments=(image,load='clear')=>({colorAttachments:[{view:image.createView(),loadOp:load,storeOp:'store',clearValue}],depthStencilAttachment:{view:depth.createView(),depthLoadOp:'clear',depthStoreOp:'store',depthClearValue:1}});
        if(!workstation||(backdrop&&worldDirty)){
          const rp=commands.beginRenderPass(attachments(reflectionImage));
          if(reflectionCount){rp.setPipeline(pipeline);rp.setBindGroup(0,device.createBindGroup({layout:pipeline.getBindGroupLayout(0),entries:[{binding:0,resource:{buffer:reflectionGeometry}},{binding:1,resource:{buffer:sceneMaterials}}]}));rp.draw(reflectionCount);}rp.end();
          const pass=commands.beginRenderPass(attachments(retainedImage));pass.setPipeline(pipeline);pass.setBindGroup(0,sceneGroup);
          const worldCount=workstation?Math.max(0,count-6):count;if(worldCount)pass.draw(worldCount);pass.end();
          scenePasses.plants(commands,retainedImage,depth);
          if(scenePasses.hasWater)scenePasses.water(commands,retainedImage,depth,reflectionImage,worldImage);
          else commands.copyTextureToTexture({texture:retainedImage},{texture:worldImage},[width,height]);
          worldDirty=false;
        }
        if(workstation&&baked){
          baked.galaxy.prepare(commands);
          if(backdrop)commands.copyTextureToTexture({texture:worldImage},{texture:retainedImage},[width,height]);
          const pass=commands.beginRenderPass(attachments(retainedImage,backdrop?'load':'clear'));
          pass.setBindGroup(0,baked.binding);
          if(baked.galaxy.active()){baked.galaxy.draw(pass,[width,height],baked.sample_galaxy?.clip);}
          else if(baked.plain){pass.setPipeline(baked.background);pass.draw(6,1,Math.max(0,count-6));}
          pass.setBindGroup(0,baked.binding);
          pass.setPipeline(baked.render);pass.draw(6,baked.sprites);
          pass.setPipeline(baked.overlay);pass.draw(6,1,Math.max(0,count-6));pass.end();
          commands.copyTextureToTexture({texture:retainedImage},{texture:screen},[width,height]);
        }else commands.copyTextureToTexture({texture:worldImage},{texture:screen},[width,height]);
        overlays.draw();
        device.queue.submit([commands.finish()]);scenePasses?.submitted();dirty = false;
        return { ...controls, workstation, sprites:baked?.sprites??0, drawn: true, closed, width, height, aspect: width / height,logical_width:canvas.clientWidth,logical_height:canvas.clientHeight };
      }
      case 11: closed = true; pause.set(false,null); return {};
      case 17: case 18: case 19: case 22: overlays.set(op,value);return {};
      case 16: pause.set(value.visible,value.frame);return {};
      case 15: await device.queue.onSubmittedWorkDone();return {};
      default: throw new Error(`Browser graphics operation ${op} is not connected`);
    }
  }
  return {
    device,
    imports: {
      async graphics_request(op, ptr, length) {
        try { reply = encoder.encode(JSON.stringify(await request(op, JSON.parse(decoder.decode(bytes(ptr, length)))))); }
        catch (error) { reply = encoder.encode(JSON.stringify({ error: String(error.message ?? error) })); }
        return reply.length <= MAX_REPLY ? reply.length : -1;
      },
      graphics_reply(ptr, capacity) {
        if (capacity !== reply.length) return 0;
        bytes(ptr, capacity).set(reply); return reply.length;
      },
      graphics_bytes(op,offset,ptr,length) {
        try {
         if(failure)throw new Error(failure);
         if(op>=30){scenePasses.upload(op,offset,bytes(ptr,length));dirty=true;return 0;}
         const target=op===0?materials:op===1?sceneMaterials:op===20?baked?.images:op===21?baked?.auxiliary:op===22?baked?.metadata:op===23?baked?.film:null;
         if(!target||offset%4||length%4||offset+length>target.size)throw new Error('Invalid GPU buffer upload');
         device.queue.writeBuffer(target,offset,bytes(ptr,length));dirty=true;if(op===1)worldDirty=true;return 0;
        }catch(error){failure=String(error.message||error);return -1;}
      },
      graphics_upload(op, ptr, rows, stride) {
        try {
          if (failure || closed || !ready) throw new Error(failure ?? 'Graphics session not ready');
          if ((op > 2 && op!==4) || stride !== 24) throw new Error('Browser baked workstation upload unavailable');
          if (!Number.isSafeInteger(rows) || rows < 0 || rows > MAX_TRIANGLES || ptr % 4) throw new Error('Invalid triangle range');
          const raw = bytes(ptr, rows * stride * 4);
          const converted = interleaveTriangles(new Float32Array(raw.buffer, raw.byteOffset, rows * stride));
          if(op===4){reflectionGeometry??=device.createBuffer({size:SCENE_BYTES*2,usage:GPUBufferUsage.STORAGE|GPUBufferUsage.COPY_DST});device.queue.writeBuffer(reflectionGeometry,0,converted);reflectionCount=rows*3;return 0;}
          const next = op === 0 ? [converted, new Float32Array(), new Float32Array()] : spans.map((s, i) => i === op ? converted : s);
          if (next.reduce((n, s) => n + s.length, 0) > MAX_TRIANGLES * 24) throw new Error('Composed scene exceeds capacity');
          let offset = 0;
          next.forEach((s, i) => { if (s.length) device.queue.writeBuffer(geometry, offset, s); offset += s.byteLength; spans[i] = s; });
          count = offset / 32; dirty = true;worldDirty=true; return 0;
        } catch (error) { failure = String(error.message ?? error); return -1; }
      },
    },
  };
}
