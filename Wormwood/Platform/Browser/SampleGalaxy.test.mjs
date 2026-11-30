import test from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {createSampleGalaxy,galaxyTargetSize,galaxyUniforms} from './SampleGalaxy.mjs';

const frame={active:true,size:[1920,1080],camera:[-0.15,0.68,11.5,-0.12],offset:[0,15],time:10,samples:[]};

test('reference camera ABI and capped logical render dimensions survive the browser boundary',()=>{
  assert.deepEqual(galaxyTargetSize([3840,2160]),[1600,900]);
  assert.deepEqual(galaxyTargetSize([721,481]),[721,481]);
  const data=galaxyUniforms(frame,[1,2,3],[4,5,6],10,[0,15]);
  assert.equal(data.byteLength,1888);
  assert.deepEqual([...data.slice(68,71)],[1,2,3]);
  assert.deepEqual([...data.slice(72,75)],[4,5,6]);
  assert.equal(data[76],10);
  assert.equal(data[79],11.5);
  assert.deepEqual([...data.slice(80,84)],[1920,1080,0,15]);
  assert.ok(Math.abs(data[91]-0.62)<1e-7);
  assert.equal(data[95],1);
});

test('reference HDR copy and final display retain separate queued uniform buffers',async()=>{
  globalThis.GPUBufferUsage={COPY_DST:1,UNIFORM:2,VERTEX:4};
  globalThis.GPUTextureUsage={RENDER_ATTACHMENT:1,TEXTURE_BINDING:2};
  globalThis.GPUShaderStage={VERTEX:1,FRAGMENT:2};
  const writes=[],textures=[],pipelines=[];
  const device={
    queue:{writeBuffer:(buffer,offset,data)=>writes.push({buffer,offset,data:new Uint8Array(data.buffer??data,data.byteOffset??0,data.byteLength).slice()})},
    createShaderModule:descriptor=>({...descriptor,getCompilationInfo:async()=>({messages:[]})}),
    createBindGroupLayout:descriptor=>descriptor,
    createPipelineLayout:descriptor=>descriptor,
    createBindGroup:descriptor=>descriptor,
    createSampler:descriptor=>descriptor,
    createRenderPipelineAsync:async descriptor=>{pipelines.push(descriptor);return descriptor;},
    createBuffer:descriptor=>({...descriptor,destroy(){this.destroyed=true;}}),
    createTexture:descriptor=>{const texture={...descriptor,createView(){return {texture:this};},destroy(){this.destroyed=true;}};textures.push(texture);return texture;},
  };
  const load=path=>readFile(new URL('../../'+path,import.meta.url));
  const galaxy=await createSampleGalaxy(device,'rgba8unorm',load);
  const passes=[];
  const encoder={beginRenderPass:descriptor=>{const pass={descriptor,draws:[],setPipeline(){},setBindGroup(){},setVertexBuffer(){},draw(...args){this.draws.push(args);},end(){}};passes.push(pass);return pass;}};
  galaxy.update(frame);writes.length=0;galaxy.prepare(encoder);
  assert.equal(passes.length,2);
  assert.deepEqual(textures.map(t=>t.size),[[800,450],[1600,900]]);
  assert.deepEqual(passes[1].draws,[[6],[6,42000]]);
  assert.equal(new Set(writes.map(w=>w.buffer)).size,4);
  assert.deepEqual(writes.map(w=>new Float32Array(w.data.buffer)[76]),[10,0,10,1]);
  assert.deepEqual(writes.map(w=>new Float32Array(w.data.buffer)[83]),[0,0,0,15]);
  assert.equal(pipelines[2].fragment.targets[0].format,'rgba16float');
  assert.equal(pipelines[2].fragment.targets[0].blend.color.dstFactor,'one');
  galaxy.update({active:false});galaxy.prepare(encoder);assert.equal(passes.length,2);
  galaxy.destroy();assert.ok(textures.every(t=>t.destroyed));
});
