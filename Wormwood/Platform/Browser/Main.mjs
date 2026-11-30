import {createPluginQueue} from './PluginQueue.mjs';
import {readPluginPacket} from './PluginPacket.mjs';
import {authorizeWebRuntime} from './WebAccess.mjs';
import {installHostConnection} from './HostConnection.mjs';
import {localPairingState,MIRROR_WEB_DAW_ORIGIN} from './LocalPairing.mjs';
import {openSaves,sessionStoreName} from './Storage.mjs';
import {createAudioHost} from './AudioHost.mjs';
import {openAudioImport} from './ImportAudio.mjs';
import {createGraphicsHost} from './GraphicsHost.mjs';
import {createSaveCoordinator} from './SaveCoordinator.mjs';
import {createProjectApply} from './ProjectApply.mjs';
import {acquireSessionLease} from './SessionLease.mjs';
const canvas=document.querySelector('#game'),status=document.querySelector('#status'),start=document.querySelector('#start'),button=document.querySelector('#start-button'),progress=document.querySelector('#loading');
const STARTUP_SLOW_MS=25000;
const reloadButton=document.createElement('button');
reloadButton.type='button';reloadButton.textContent='Reload Mirror';reloadButton.hidden=true;
reloadButton.onclick=()=>location.reload();
progress.after(reloadButton);
const resource=path=>new URL(path,import.meta.url);
const mode=new URL(location).searchParams.get('mode')==='game'?'game':'daw';
let worker,host,audio,saveCoordinator,projectApply;
let startup,startupTimer;
let releaseLease;
let projectWorkerDrew=false;
const leaseReady=acquireSessionLease(sessionStoreName()).then(release=>{releaseLease=release;});
// A competing tab is a normal user-facing condition, not an unhandled rejection.
leaseReady.catch(()=>{});
const pluginQueuePreview=location.hostname==='127.0.0.1'&&new URL(location).searchParams.get('plugin-queue')==='1';
const deepLookahead=pluginQueuePreview&&new URL(location).searchParams.get("deep-lookahead")==="1";
const openingDirectHost=location.origin===MIRROR_WEB_DAW_ORIGIN&&!!localPairingState(location.href);
const pluginQueue=createPluginQueue(packet=>syncPanel.processPlugin(packet),{
 processMany:packets=>syncPanel.processPlugins(packets),
 canBatch:()=>syncPanel.supportsPluginBatch(),
 capacity:deepLookahead?48:(pluginQueuePreview||openingDirectHost)?24:8,
});
const syncPanel=installHostConnection({
 checkpoint:async()=>{await leaseReady;return saveCoordinator?.checkpoint();},
 applyDesktopProject:options=>projectApply?.apply(options)??{applied:false,reason:'unsupported'},
 projectEngineStarted:()=>projectWorkerDrew,
 onPluginReset:()=>pluginQueue.reset(),
});
addEventListener('pagehide',()=>{finishStartup();pluginQueue.close();projectApply?.close();worker?.terminate();saveCoordinator?.close();releaseLease?.();},{once:true});
addEventListener('pageshow',event=>{if(event.persisted)location.reload();});
globalThis.mirrorStatus={requests:0,uploads:0,draws:0,logs:[]};
function resize(){const scale=Math.min(devicePixelRatio||1,2);canvas.width=Math.round(innerWidth*scale);canvas.height=Math.round(innerHeight*scale);}
resize();addEventListener('resize',resize);
function clearStartupTimer(){clearTimeout(startupTimer);startupTimer=undefined;}
function finishStartup(){clearStartupTimer();startup=undefined;reloadButton.hidden=true;progress.hidden=true;}
function renderStartup(){
 if(!startup||document.hidden)return;
 const remaining=STARTUP_SLOW_MS-(performance.now()-startup.lastProgress);
 const slow=remaining<=0;
 const text=slow?`${startup.message}\nThis is taking longer than usual. Keep this tab open to wait, or reload. Your saved project stays in this browser.`:startup.message;
 if(status.textContent!==text)status.textContent=text;
 reloadButton.hidden=!slow;
 if(!slow&&startupTimer===undefined)startupTimer=setTimeout(()=>{startupTimer=undefined;renderStartup();},remaining);
}
function showStartup(stage,message,loaded=0,total=0){
 if(!startup)return;
 if(stage!==startup.stage){startup.stage=stage;startup.loaded=0;startup.lastProgress=performance.now();}
 if(Number.isFinite(loaded)&&loaded>startup.loaded){startup.loaded=loaded;startup.lastProgress=performance.now();}
 startup.message=message;
 if(Number.isFinite(total)&&total>0&&Number.isFinite(loaded)&&loaded>=0){progress.max=total;progress.value=loaded;}
 else progress.removeAttribute('value');
 renderStartup();
}
document.addEventListener('visibilitychange',()=>{
 if(!startup)return;
 const now=performance.now();
 if(document.hidden){startup.hiddenSince=now;clearStartupTimer();return;}
 // A background tab can throttle timers or rendering. Only time spent in
 // the visible tab counts toward the warning shown to the user.
 if(startup.hiddenSince!==null)startup.lastProgress+=now-Math.max(startup.lastProgress,startup.hiddenSince);
 startup.hiddenSince=null;
 renderStartup();
});
function fail(error){finishStartup();pluginQueue.close();projectApply?.close(error);console.error(error);const message=navigator.onLine?String(error.message||error).split('\n')[0].slice(0,300):'This part of Mirror is not loaded for offline use. Reconnect and reload. Your last saved project is kept.';saveCoordinator?.close(Error(message));start.hidden=false;status.textContent=message;button.textContent='Reload Mirror';button.disabled=false;button.onclick=()=>location.reload();worker?.terminate();audio?.context.close();}
button.onclick=async()=>{
 button.disabled=true;progress.hidden=false;progress.removeAttribute('value');
 startup={stage:'',message:'',loaded:0,lastProgress:performance.now(),hiddenSince:document.hidden?performance.now():null};
 showStartup('browser-tab','Opening this browser tab…');
 try{
  await leaseReady;
  if(document.documentElement.dataset.paidAccess==='required'){
   showStartup('purchase','Checking your Mirror purchase…');
   const access=await authorizeWebRuntime();
   if(!access.allowed){finishStartup();button.disabled=false;
    if(access.reason==='sign-in'){syncPanel.openAccount();status.textContent='Sign in to your Mirror account, then press Start Mirror.';}
    else{status.textContent='Mirror ownership is required. Your local saves are unchanged.';document.querySelector('#purchase-link')?.removeAttribute('hidden');}
    return;
   }
  }
  if(!crossOriginIsolated)throw new Error('This page requires cross-origin isolation');
  showStartup('shader-download','Loading Mirror’s renderer files…');
  const shaderResponse=await fetch(resource('./assets/Procedures/Shaders/triangle.wgsl'));if(!shaderResponse.ok)throw Error('Could not load Mirror. Please reload to try again.');const shader=await shaderResponse.text();
  showStartup('saved-project','Opening your saved project…');
  const saves=await openSaves(sessionStoreName());const savedFiles=await saves.load();
  showStartup('font','Loading Mirror’s interface font…');
  const font=new FontFace('Mirror Interface',`url(${resource('./assets/Procedures/Fonts/AlegreyaSans-Regular.ttf')})`);
  document.fonts.add(await font.load());
  showStartup('audio','Starting browser audio…');
  audio=await createAudioHost({preparationFrames:()=>syncPanel.pluginPreparationFrames()});globalThis.mirrorAudio=audio;
  const bridge=new SharedArrayBuffer(32*1024*1024+16),control=new Int32Array(bridge,0,4),shared=new Uint8Array(bridge,16);
  const memory=new WebAssembly.Memory({initial:512});
  showStartup('webgpu','Preparing Mirror’s WebGPU renderer…');
  host=await createGraphicsHost({canvas,memory,shaderSource:shader,standalone:mode==='daw'});
  worker=new Worker(resource('./GameWorker.mjs'),{type:'module'});
  let firstFrameRequested=false;
  saveCoordinator=createSaveCoordinator({write:files=>saves.write(files),request:id=>Atomics.store(control,2,id)});
  projectApply=createProjectApply({save:files=>saveCoordinator.receive({files}),request:id=>Atomics.store(control,3,id)});
  worker.onmessage=async({data})=>{
   if(data.type==='rpc'){globalThis.mirrorStatus.requests++;globalThis.mirrorStatus.last=data.args;
    let result=-1;
    try{
     const [op,a,b]=data.args;
     if(data.kind==='project_apply_read'){result=projectApply.read(op,a,b,shared);}
     else if(data.kind==='project_apply_commit'){result=await projectApply.commit(op);}
     else if(data.kind==='plugin_process'){globalThis.mirrorStatus.pluginRequests=(globalThis.mirrorStatus.pluginRequests||0)+1;
      const packet=readPluginPacket(shared,op);
      await pluginQueue.waitForIdle();
      const reply=await syncPanel.processPlugin(packet);const bytes=new TextEncoder().encode(JSON.stringify(reply));
      if(bytes.length>512*1024)throw Error('Remote plug-in response too large');shared.set(bytes);result=bytes.length;
     }
     else if(data.kind==='plugin_submit'){
      result=pluginQueue.submit(readPluginPacket(shared,op));
      if(result>0)globalThis.mirrorStatus.pluginQueued=(globalThis.mirrorStatus.pluginQueued||0)+1;
     }
     else if(data.kind==='plugin_poll'){
      result=pluginQueue.poll(op,shared);
      if(result>0)globalThis.mirrorStatus.pluginDelivered=(globalThis.mirrorStatus.pluginDelivered||0)+1;
     }
     else if(data.kind==='plugin_discard'){pluginQueue.discard(op);result=0;}
     else if(data.kind==='audio_request'){result=op===4?Number(location.hostname==='127.0.0.1'&&new URL(location).searchParams.get('audio-diagnostics')==='1'):audio.request(op);}
     else if(data.kind==='audio_status'){if(op>65536)throw Error('Audio diagnostic packet too large');audio.stats.transport=JSON.parse(new TextDecoder().decode(shared.slice(0,op)));result=0;}
     else if(data.kind==='audio_write'){result=audio.write(shared.subarray(0,op*8),op);}
     else if(data.kind==='request'){
      new Uint8Array(memory.buffer).set(shared.subarray(0,a));
      if(op===10){
       if(firstFrameRequested)await new Promise(requestAnimationFrame);
       else{
        // The prepared graphics host starts dirty. Render the initial frame
        // without holding the worker behind an animation-frame callback.
        firstFrameRequested=true;
        showStartup('first-frame',mode==='daw'?'Drawing the first workstation frame…':'Drawing the first game frame…');
       }
      }
      if(op===50){openAudioImport({audio,saves});result=2;new Uint8Array(memory.buffer).set(new TextEncoder().encode('{}'));}
      else result=await host.imports.graphics_request(op,0,a);if(op===10){
       globalThis.mirrorStatus.draws++;
       if(result>=0){host.imports.graphics_reply(0,result);try{const frame=JSON.parse(new TextDecoder().decode(new Uint8Array(memory.buffer,0,result)));globalThis.mirrorStatus.frame=frame;
        if(frame.drawn){if(!projectWorkerDrew)finishStartup();projectWorkerDrew=true;status.textContent='';start.hidden=true;}
       }catch{}}
      }
      if(result>=0){if(op!==50)host.imports.graphics_reply(0,result);shared.set(new Uint8Array(memory.buffer,0,result));}
     }else if(data.kind==='bytes'){
      new Uint8Array(memory.buffer).set(shared.subarray(0,b));result=host.imports.graphics_bytes(op,a,0,b);
     }else{
      new Uint8Array(memory.buffer).set(shared.subarray(0,a*b*4));result=host.imports.graphics_upload(op,0,a,b);
     }
    }catch(error){if(data.kind==='plugin_process')globalThis.mirrorStatus.pluginError=String(error.message);console.error(error);start.hidden=false;status.textContent=String(error.message);}
    Atomics.store(control,1,result);Atomics.store(control,0,1);Atomics.notify(control,0);
   }else if(data.type==='save'){saveCoordinator.receive(data).then(()=>{if(!data.checkpoint)syncPanel?.saved(data.files??[]);}).catch(error=>{console.error('Saving failed:',error);start.hidden=false;status.textContent='Browser storage is full or unavailable. Your latest changes could not be saved.';progress.hidden=true;});}
   else if(data.type==='project-apply-ready'){projectApply.enable();}
   else if(data.type==='project-apply-result'){projectApply.receive(data);}
   else if(data.type==='log') {globalThis.mirrorStatus.logs.push(data.line);if(mirrorStatus.logs.length>100)mirrorStatus.logs.shift();console.log(data.line);}
   else if(data.type==='progress'&&typeof data.message==='string')showStartup(data.stage??(data.loaded!==undefined?'engine-download':data.message),data.message,data.loaded,data.total);
   else if(data.type==='error'){fail(new Error(data.error));}
   else if(data.type==='exit'){fail(new Error(data.code?'Mirror stopped unexpectedly. Please reload to try again.':'Mirror is closed.'));}
  };
  worker.onerror=event=>fail(new Error(event.message));
  const params=new URL(location).searchParams;
  showStartup('worker','Starting the Mirror engine…');
  worker.postMessage({type:'start',bridge,savedFiles,mode,visualOnly:params.has('visual-only'),
   pluginQueuePreview:pluginQueuePreview||openingDirectHost||syncPanel.usesDirectHost(),deepLookahead});
  canvas.focus();
 }catch(error){fail(error);}
};
