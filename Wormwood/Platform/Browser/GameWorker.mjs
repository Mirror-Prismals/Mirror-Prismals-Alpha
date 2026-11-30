import createChuck from './chuck.mjs';
import {clockPoll} from './WasiClock.mjs';
import { WASI, File, Directory, OpenFile, PreopenDirectory, ConsoleStdout } from './wasi/index.js';
class AssetFile extends File {
  constructor(path,size,onRead) {
    super(new Uint8Array());
    this.path=path; this.expectedSize=size; this.loaded=false; this.onRead=onRead;
  }
  async preload(onBytes) {
    if(this.loaded)return;
    const response=await fetch(new URL(`./assets/${this.path}`,import.meta.url));
    if(!response.ok)throw Error(`Game asset ${this.path}: HTTP ${response.status}`);
    let bytes;
    if(onBytes&&response.body){
      bytes=new Uint8Array(this.expectedSize);
      const reader=response.body.getReader();
      let offset=0;
      try{
        while(true){
          const {done,value}=await reader.read();
          if(done)break;
          if(offset+value.length>bytes.length)throw Error(`Unexpected game asset size: ${this.path}`);
          bytes.set(value,offset);offset+=value.length;onBytes(value.length);
        }
      }finally{reader.releaseLock();}
      if(offset!==bytes.length)throw Error(`Truncated game asset ${this.path}`);
    }else bytes=new Uint8Array(await response.arrayBuffer());
    if(bytes.length!==this.expectedSize)throw Error(`Truncated game asset ${this.path}`);
    this.data=bytes;this.loaded=true;
  }
  stat() { const stat=super.stat();stat.size=BigInt(this.expectedSize);return stat; }
  path_open(...args) {
    if (!this.loaded) {
      this.onRead?.(this.path);
      const request=new XMLHttpRequest();request.open('GET',new URL(`./assets/${this.path}`,import.meta.url),false);request.responseType='arraybuffer';request.send();
      if(request.status!==200)throw new Error(`Game asset ${this.path}: HTTP ${request.status}`);
      this.data=new Uint8Array(request.response);this.loaded=true;
      if(this.data.byteLength!==this.expectedSize)throw new Error(`Truncated game asset ${this.path}`);
    }
    return super.path_open(...args);
  }
}

async function loadDefaultArtwork(assets,savedFiles,progress) {
 const prefs=savedFiles?.find(file=>file.path==='settings.json');
 if(prefs){
  let theme;
  try{theme=JSON.parse(new TextDecoder().decode(prefs.bytes))?.theme;}catch{return;}
  if(theme&&theme!=='July')return;
 }
 // The default DAW uses these same atlases on its first frame. Fetch them
 // concurrently and keep the bytes in the files that WASI will open.
 const file=path=>path.split('/').reduce((dir,name)=>dir?.contents?.get(name),assets);
 const artwork=[
  file('Art/AudioWorkstation/Baked/images.rgba32f'),
  file('Art/AudioWorkstation/BubbleNotes/Baked/images.rgba8'),
  file('Art/AudioWorkstation/DrumPads/images.rgba8'),
 ];
 if(!artwork.every(entry=>entry instanceof AssetFile&&entry.expectedSize>0&&entry.expectedSize<=128*1024*1024))return;
 const total=artwork.reduce((sum,entry)=>sum+entry.expectedSize,0);
 let loaded=0,lastReport=performance.now();
 const report=()=>progress('workstation-atlases','Loading workstation artwork…',loaded,total);
 report();
 await Promise.all(artwork.map(entry=>entry.preload(count=>{
  loaded+=count;
  const now=performance.now();
  if(now-lastReport>=100){lastReport=now;report();}
 })));
}

const startupFiles=new Set([
 'BaseSystem/registry.json','BaseSystem/circuit_breaker.json','Mods/enabled.json',
 'Procedures/functionregistry.json','Procedures/systems.json',
 'Procedures/theatre_line_array.json','Procedures/player_controls.json','Procedures/caves.json',
 ...[
  'Theatre/venue_mesh.json','Theatre/stage_lighting_mesh.json','Phone/phone_mesh.json',
  'VirtualMicrophone/microphone_mesh.json','Glasses/glasses_mesh.json','Crafting/crafting_mesh.json',
 ].map(path=>'Procedures/Assets/'+path),
 ...[
  'Baked/manifest.json','BubbleNotes/Baked/manifest.json','Baked/Clips/manifest.json','Baked/LiquidInk/manifest.json','DrumPads/manifest.json',
  'DecorativeControls/controls.json','DecorativeControls/controls.bin','GemPanels/GemPanels_runtime.json','GemPanels/GemPanels_AgX.bin',
  ...['Broad','Tall','Compact','Strip'].map(shape=>`GemPanels/GemPanel_${shape}.glb`),
  'BubbleNotes/BubbleNotes_runtime.json','BubbleNotes/BubbleNotes_runtime.bin',
  'ControlEngraving/control_engraving.json','ControlEngraving/control_engraving.bin',
  ...['InputMonitor','EdisonHardware','CrosswalkArming','Timeline'].flatMap(dir=>[`${dir}/runtime.json`,`${dir}/runtime.bin`]),
  'EdisonHardware/connected.json','EdisonHardware/connected.bin',
  'LaserEngraving/engraving.json','LaserEngraving/engraving.bin','LaserEngraving/density.bin',
 ].map(path=>'Art/AudioWorkstation/'+path),
]);

async function loadAssets(onRead) {
 const response=await fetch(new URL('./assets.json',import.meta.url));
 if(!response.ok)throw Error('Could not load the Mirror asset catalog.');
 const entries=await response.json();
 const assets=new Directory(new Map()),startup=[];
 for(const entry of entries){
  let dir=assets;const path=entry.path.split('/');const leaf=path.pop();
  for(const part of path){if(!dir.contents.has(part))dir.contents.set(part,new Directory(new Map()));dir=dir.contents.get(part);}
  const file=new AssetFile(entry.path,entry.bytes,onRead);dir.contents.set(leaf,file);
  // WASI starts synchronously. Fetch its small contract and sound files in
  // parallel before it would otherwise request each one in a separate round trip.
  if(startupFiles.has(entry.path)||/^Systems\/[^/]+\.json$/.test(entry.path)
    ||(entry.path.startsWith('Procedures/chuck/')&&entry.path.endsWith('.ck')))startup.push(file);
 }
 let next=0;
 await Promise.all(Array.from({length:Math.min(12,startup.length)},async()=>{
  for(let i=next++;i<startup.length;i=next++)await startup[i].preload();
 }));
 return assets;
}

async function compileEngine(progress) {
 const url=new URL('./mirror.wasm',import.meta.url);
 progress('engine-download','Downloading the WebDAW engine…');
 const observer=globalThis.PerformanceObserver?.supportedEntryTypes?.includes('resource')?
  new PerformanceObserver(entries=>{
   if(entries.getEntries().some(entry=>entry.name===url.href)){
    progress('engine-compile','Compiling the WebDAW engine…');
   }
  }):null;
 observer?.observe({type:'resource'});
 try{
  const response=await fetch(url);
  if(!response.ok)throw Error('Could not download Mirror. Please reload to try again.');
  // Keep the original HTTP response so the browser can stream compilation and
  // retain its own compiled-code cache for this immutable release URL.
  const mime=response.headers.get('Content-Type')?.split(';')[0].trim().toLowerCase();
  const source=mime==='application/wasm'?response:new Response(response.body,{headers:{'Content-Type':'application/wasm'}});
  return await WebAssembly.compileStreaming(source);
 }finally{observer?.disconnect();}
}

self.onmessage=async ({data})=>{
 if(data.type!=='start')return;
 try {
  const control=new Int32Array(data.bridge,0,4),shared=new Uint8Array(data.bridge,16);
  let instance,output;let lastSave=0,acknowledgedCheckpoint=0,acknowledgedApply=0;const savedHashes=new Map();
  let startupStage='',starting=true;
  function progress(stage,message,loaded=0,total=0){
   if(!starting||(stage===startupStage&&!total))return;
   startupStage=stage;postMessage({type:'progress',stage,message,loaded,total});
  }
  const projectPath='USER/Workstation/Current.wormwood';
  function hashBytes(bytes){let hash=2166136261;for(const byte of bytes)hash=Math.imul(hash^byte,16777619)>>>0;return hash;}
  function checkpoint(acknowledge=0,revision){
   if((performance.now()-lastSave<1500&&!acknowledge)||!output)return;lastSave=performance.now();
   const changed=[];
   function visit(dir,prefix=''){for(const [name,node]of dir.contents){const path=prefix+name;if(node instanceof Directory)visit(node,path+'/');else if(node instanceof File&&/^(USER\/|settings\.json$|vegetation\.json$)/.test(path)){
    const hash=hashBytes(node.data);
    if(savedHashes.get(path)!==hash||(acknowledge&&path===projectPath)){savedHashes.set(path,hash);changed.push({path,bytes:node.data.slice()});}
   }}}
   visit(output);if(changed.length||acknowledge)postMessage({type:'save',files:changed,checkpoint:acknowledge,checkpointRevision:revision});
  }
  const mem=()=>new Uint8Array(instance.exports.memory.buffer);
  function rpc(kind,args,payload) {
    if(payload&&payload.length>shared.length)throw new Error('Browser bridge packet exceeds capacity');
    if(payload)shared.set(payload);
    Atomics.store(control,0,0);postMessage({type:'rpc',kind,args});
    const status=Atomics.wait(control,0,0,120000);
    if(status==='timed-out')throw new Error('Browser host stopped responding');
    return Atomics.load(control,1);
  }
  let lastReply,pluginReply;
  const imports={
    // LayerFive services this request after the project pump, explicitly
    // rejecting busy recording/freezing instead of acknowledging an old file.
    save_checkpoint_request(){const request=Atomics.load(control,2);return request>acknowledgedCheckpoint?request:0;},
    save_checkpoint_result(id,ptr,len,revision){acknowledgedCheckpoint=id;if(len){const error=new TextDecoder().decode(mem().subarray(ptr,ptr+Math.min(len,4096)));postMessage({type:'save',files:[],checkpoint:id,checkpointError:error});}else checkpoint(id,revision===undefined?undefined:Number(BigInt.asUintN(64,revision)));},
    project_apply_request(){const id=Atomics.load(control,3);return id>acknowledgedApply?id:0;},
    project_apply_read(id,offset,ptr,len){
      const size=rpc('project_apply_read',[id,offset,len]);
      if(size!==len)return -1;
      mem().set(shared.subarray(0,size),ptr);
      return size;
    },
    project_apply_commit(id,ptr,len){
      const directory=output.contents.get('USER')?.contents.get('Workstation');
      if(!directory?.contents.has('Current.wormwood'))return -1;
      const bytes=mem().slice(ptr,ptr+len),file=new File(bytes),hash=hashBytes(bytes);
      const status=rpc('project_apply_commit',[id]);
      if(status!==0)return status;
      directory.contents.set('Current.wormwood',file);savedHashes.set(projectPath,hash);
      return 0;
    },
    project_apply_result(id,status,ptr,len){
      acknowledgedApply=id;
      const error=len?new TextDecoder().decode(mem().subarray(ptr,ptr+Math.min(len,4096))):'';
      postMessage({type:'project-apply-result',id,status,error});
    },
    plugin_process(ptr,len){const n=rpc('plugin_process',[len],mem().slice(ptr,ptr+len));pluginReply=shared.slice(0,Math.max(0,n));return n;},
    plugin_submit(ptr,len){return rpc('plugin_submit',[len],mem().subarray(ptr,ptr+len));},
    plugin_poll(id){const n=rpc('plugin_poll',[id]);pluginReply=n>0?shared.slice(0,n):null;return n;},
    plugin_discard(id){rpc('plugin_discard',[id]);},
    plugin_reply(ptr,len){if(!pluginReply||pluginReply.length!==len)return 0;mem().set(pluginReply,ptr);return len;},
    browser_import_audio(){rpc('request',[50,2],new TextEncoder().encode('{}'));},
    audio_request(op,ptr,len){if(op===5){if(len>65536)return -1;return rpc('audio_status',[len],mem().slice(ptr,ptr+len));}return rpc('audio_request',[op]);},
    audio_write(left,right,frames){const pcm=new Uint8Array(frames*8);pcm.set(mem().subarray(left,left+frames*4));pcm.set(mem().subarray(right,right+frames*4),frames*4);return rpc('audio_write',[frames],pcm);},
    graphics_request(op,ptr,len){
      if(op===20)progress('webgpu-shaders','Preparing workstation shaders…');
      if(op===10){progress('first-frame','Drawing the first workstation frame…');checkpoint();}
      const n=rpc('request',[op,len],mem().slice(ptr,ptr+len));
      if(op===10&&n>=0)starting=false;
      lastReply=shared.slice(0,Math.max(0,n));return n;
    },
    graphics_reply(ptr,len){if(!lastReply||lastReply.length!==len)return 0;mem().set(lastReply,ptr);return len;},
    graphics_bytes(op,offset,ptr,len){
      const step=op>=30&&op<=32?len:4*1024*1024;
      for(let at=0;at<len;at+=step){const size=Math.min(step,len-at);if(rpc('bytes',[op,offset+at,size],mem().subarray(ptr+at,ptr+at+size))<0)return -1;}return 0;
    },
    graphics_upload(op,ptr,rows,stride){const size=rows*stride*4;return rpc('upload',[op,rows,stride],mem().subarray(ptr,ptr+size));},
  };
  const [module,chuck,assets]=await Promise.all([
   compileEngine(progress),
   createChuck({print:line=>postMessage({type:'log',line}),printErr:line=>postMessage({type:'log',line})}),
   loadAssets(path=>{
    if(path.endsWith('/BubbleNotes/Baked/images.rgba8'))progress('piano-roll-art','Loading piano roll artwork…');
    else if(path.endsWith('/Baked/images.rgba32f'))progress('panel-art','Loading workstation panels…');
    else if(path.startsWith('Art/AudioWorkstation/'))progress('workstation-art','Loading workstation artwork…');
   }),
  ]);
  if(data.mode==='daw')await loadDefaultArtwork(assets,data.savedFiles,progress);
  progress('engine-start','Starting the audio workstation…');
  if(data.visualOnly){
    const registryPath=assets.contents.get('BaseSystem').contents;
    const registry=JSON.parse(new TextDecoder().decode(registryPath.get('registry.json').data));registry.EnvironmentAudioSystem=false;
    registryPath.set('registry.json',new File(new TextEncoder().encode(JSON.stringify(registry))));
    postMessage({type:'log',line:'Visual platform test: audio disabled explicitly'});
  }
  output=new Directory(new Map());
  for(const file of data.savedFiles??[]){
   // The page owns merge metadata. The worker may save its engine data only.
   if(file.path==='USER/host-base.json'||!/^(USER\/|settings\.json$|vegetation\.json$)/.test(file.path)||file.path.includes('..'))continue;
   let dir=output;const parts=file.path.split('/'),name=parts.pop();for(const part of parts){if(!dir.contents.has(part))dir.contents.set(part,new Directory(new Map()));dir=dir.contents.get(part);}dir.contents.set(name,new File(file.bytes));
  }
  const fds=[new OpenFile(new File([])),ConsoleStdout.lineBuffered(line=>postMessage({type:'log',line})),ConsoleStdout.lineBuffered(line=>postMessage({type:'log',line})),new PreopenDirectory('/assets',assets.contents),new PreopenDirectory('/save',output.contents)];
  const env=['WORMWOOD_ASSET_ROOT=/assets','WORMWOOD_OUTPUT_ROOT=/save','HOME=/save','WORMWOOD_USER_ROOT=/save/USER','WORMWOOD_SETTINGS_PATH=/save/settings.json'];
  if(data.pluginQueuePreview)env.push('WORMWOOD_BROWSER_PLUGIN_QUEUE=1');
  if(data.pluginQueuePreview&&data.deepLookahead)env.push('WORMWOOD_BROWSER_DEEP_LOOKAHEAD=1');
  const wasi=new WASI(['mirror'],env,fds,{debug:false});
  wasi.wasiImport.poll_oneoff=clockPoll(()=>instance.exports.memory);
  const string=ptr=>{const bytes=mem();let end=ptr;while(end<bytes.length&&bytes[end])end++;return new TextDecoder().decode(bytes.subarray(ptr,end));};
  const allocString=value=>{const n=chuck.lengthBytesUTF8(value)+1;const p=chuck._malloc(n);chuck.stringToUTF8(value,p,n);return p;};
  const copyError=(from,to,capacity)=>mem().set(chuck.HEAPU8.subarray(from,from+capacity),to);
  const nativeAudio={
    mirror_chuck_open(rate,error,capacity){const e=chuck._malloc(capacity);chuck.HEAPU8.fill(0,e,e+capacity);try{const vm=chuck._mirror_chuck_open(rate,e,capacity);copyError(e,error,capacity);return vm;}finally{chuck._free(e);}},
    mirror_chuck_close(vm){chuck._mirror_chuck_close(vm);},
    mirror_chuck_active(vm,id){return chuck._mirror_chuck_active(vm,id);},
    mirror_chuck_remove(vm,id){return chuck._mirror_chuck_remove(vm,id);},
    mirror_chuck_compile(vm,path,args,error,capacity){
      const name=string(path),argument=string(args);
      const relative=name.replace(/^\/assets\//,'');let entry=assets;
      for(const part of relative.split('/'))entry=entry?.contents?.get(part);
      if(!(entry instanceof AssetFile))throw new Error('ChucK script is not in game assets: '+name);
      entry.path_open(0,0n,0);chuck.FS.mkdirTree(name.slice(0,name.lastIndexOf('/')));chuck.FS.writeFile(name,entry.data);
      const p=allocString(name),a=allocString(argument),e=chuck._malloc(capacity);
      chuck.HEAPU8.fill(0,e,e+capacity);
      try{const result=chuck._mirror_chuck_compile(vm,p,a,e,capacity);copyError(e,error,capacity);return result;}finally{chuck._free(p);chuck._free(a);chuck._free(e);}
    },
    mirror_chuck_run(vm,output,frames){const size=frames*18*4,p=chuck._malloc(size);try{const result=chuck._mirror_chuck_run(vm,p,frames);mem().set(chuck.HEAPU8.subarray(p,p+size),output);return result;}finally{chuck._free(p);}}
  };
  instance=await WebAssembly.instantiate(module,{wasi_snapshot_preview1:wasi.wasiImport,mirror_browser:imports,env:nativeAudio});
  wasi.initialize(instance);
  if(WebAssembly.Module.imports(module).some(({module,name})=>module==='mirror_browser'&&name==='project_apply_request'))
    postMessage({type:'project-apply-ready'});
  postMessage({type:'log',line:data.mode==='daw'?'Starting Mirror in DAW-only mode':'Starting the existing Mirror game Host'});
  const result=data.mode==='daw'?instance.exports.mirror_browser_run_daw():instance.exports.mirror_browser_run();
  postMessage({type:'exit',code:result});
 }catch(error){postMessage({type:'error',error:String(error.stack||error)});}
};
