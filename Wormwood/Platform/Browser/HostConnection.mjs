import {localPairingState,localContinuation,parseLocalPairingLink} from './LocalPairing.mjs';
import {createPluginStream} from './PluginStream.mjs';
import {AUDIO_STREAM_QUALITIES,probeRemoteAudioCodecs} from './RemoteAudioCodec.mjs';
import {createRemotePluginHost} from './RemotePluginHost.mjs';
import {openSaves,sessionStoreName} from './Storage.mjs';
import {sessionCopies,PROJECT_PATH,BASE_PATH,validateCopyProject,serializeCopyBackup} from './SessionCopies.mjs';
import {connectRelay,parsePairingLink} from './SyncRelay.mjs';
import {mergeProjects} from './ProjectMerge.mjs';
import {createBackgroundSync} from './BackgroundSync.mjs';
import {pairProject,saveDesktopProject} from './PairProject.mjs';
import {applyDesktopSnapshot,equalProjectState,syncSavedCopy} from './SyncCycle.mjs';
import {installWebAccount} from './WebAccount.mjs';

const encode=value=>new TextEncoder().encode(JSON.stringify(value));
const same=(a,b)=>JSON.stringify(a)===JSON.stringify(b);
const currentCopy=()=>new URL(location).searchParams.get('host-session');
function element(tag,text,parent,className){const node=document.createElement(tag);if(text!==undefined)node.textContent=text;if(className)node.className=className;parent?.append(node);return node;}
function boundedValue(record){if(!record.present)return '(removed)';const value=JSON.stringify(record.value);return value.length>400?value.slice(0,400)+'…':value;}
function conflictLabel(path,project){
 if(!path)return 'Related tracks, clips and routing';
 const parts=path.slice(1).split('/').map(part=>part.replaceAll('~1','/').replaceAll('~0','~'));
 const field=parts.at(-1).replaceAll('_',' ');
 if(parts[0]==='tracks')return `Track “${project.tracks[parts[1]]?.name||parts[1]}” · ${field}`;
 if(parts[0]==='clips')return `Clip “${parts[1]}” · ${field}`;
 if(parts[0]==='sources')return `Audio “${parts[1]}” · ${field}`;
 if(path==='/timing/map/bpm')return 'Tempo (BPM)';
 if(path==='/zero')return 'Timeline starting point';
 return parts.join(' · ').replaceAll('_',' ');
}

// Playback and editing stay local. A live host can advance a clean browser
// project via the guarded engine loader, without replacing the tab.
export function installHostConnection({checkpoint=async()=>{},applyDesktopProject,projectEngineStarted=()=>true,onPluginReset=()=>{}}={}){
 const local=location.hostname==='127.0.0.1';
 let accountChanged=()=>{};
 const webAccount=local?{open(){},destroy(){},async requireSignIn(){return true;}}:installWebAccount({onChange:state=>accountChanged(state)});
 const panel=element('details',undefined,document.body,'session-sync');
 element('summary','Session sync',panel);
 const body=element('div',undefined,panel,'sync-body');
 // A button must not cancel a just-released canvas drag before the engine
 // consumes its final input. Save first; the dialog may then take focus.
 panel.addEventListener('mousedown',event=>{if(event.target.closest('button,.sync-auto-label'))event.preventDefault();});
 const connectedBanner=element('div','✓ Connected to desktop',body,'sync-connected');connectedBanner.hidden=true;connectedBanner.setAttribute('role','status');
 const nextStep=element('p','',connectedBanner);
 const message=element('p','Connect to open your desktop project here.',body,'sync-status');
 message.setAttribute('role','status');message.setAttribute('aria-live','polite');
 const connectivity=element('p','',body,'sync-note');
 const offline=()=>{connectivity.textContent=navigator.onLine?'':'Offline · keep working in this open tab; reconnect to sync';};
 offline();addEventListener('online',offline);addEventListener('offline',offline);
 element('h2','Desktop connection',body);
 const pairingRow=element('div',undefined,body,'sync-row');
 const input=element('input',undefined,pairingRow);input.type='password';input.placeholder=local?'Paste local pairing link':'Paste desktop pairing link';input.autocomplete='off';input.setAttribute('aria-label','Desktop pairing link');
 const connect=element('button','Connect',pairingRow);connect.type='button';
 const connectLocation=element('p','',body,'sync-note');connectLocation.hidden=true;
 const hostButtons=element('div',undefined,body,'sync-row');
 const send=element('button','Sync now',hostButtons);
 const autoLabel=element('label',undefined,body,'sync-auto-label');
 const autoBox=element('input',undefined,autoLabel);autoBox.type='checkbox';autoBox.setAttribute('aria-label','Auto-sync edits');
 element('span','Auto-sync edits',autoLabel);
 const autoStatus=element('p','Off. Use Sync now to share changes.',body,'sync-note');autoStatus.setAttribute('role','status');autoStatus.setAttribute('aria-live','polite');
 const autoNote=element('p','Changes from both devices pause for review.',body,'sync-note');
 const retryAuto=element('button','Retry background send',body);retryAuto.hidden=true;
 const historyDetails=element('details',undefined,body,'sync-history');element('summary','Host version history',historyDetails);
 const historyBox=element('select',undefined,historyDetails);historyBox.setAttribute('aria-label','Host session history');
 const historyButtons=element('div',undefined,historyDetails,'sync-row');
 const refresh=element('button','Refresh history',historyButtons);
 const restore=element('button','Restore selected on host',historyButtons);
 const open=element('button','Load desktop version',historyButtons);
 element('h2','Copies on this device',body);
 const copies=element('select',undefined,body);copies.setAttribute('aria-label','Local session copies');
 const copyButtons=element('div',undefined,body,'sync-row');
 const reopen=element('button','Open local copy',copyButtons);
 const backup=element('button','Download backup',copyButtons);
 const exportProject=element('button','Export project file',copyButtons);
 const importButton=element('button','Import backup',copyButtons);
 const fileInput=element('input',undefined,body);fileInput.type='file';fileInput.accept='.mirror-session.json,application/json';fileInput.hidden=true;
 element('p','Backups contain your project, never your account or pairing keys. Keep a downloaded copy: clearing site data removes browser saves.',body,'sync-note');
 const dialog=element('dialog',undefined,document.body,'sync-dialog');
 const pluginLabel=element('label',undefined,body,'sync-auto-label');
 const pluginBox=element('input',undefined,pluginLabel);pluginBox.type='checkbox';pluginBox.setAttribute('aria-label','Enable desktop plug-ins');
 element('span','Enable desktop plug-ins',pluginLabel);
 const qualityLabel=element('label','Streaming quality ',body,'sync-auto-label');
 const quality=element('select',undefined,qualityLabel);quality.setAttribute('aria-label','Plug-in streaming quality');
 for(const item of AUDIO_STREAM_QUALITIES){const option=element('option',item.label,quality);option.value=item.id;}
 quality.value='uncompressed';
 const qualityNote=element('p','Streaming quality affects remote plug-in audio only. Original recordings stay unchanged. Opus requires a compatible 48 kHz connection.',body,'sync-note');
 const pluginStatus=element('p','Off. Native plug-in tracks are silent until connected; their settings are retained.',body,'sync-note');pluginStatus.setAttribute('role','status');
 let hostRevision=null,pluginAttempt=0,streamSend=(path,value)=>call(path,value);
 quality.onchange=()=>{pluginAttempt++;pluginBox.checked=false;pluginHost.disconnect();pluginStatus.textContent='Quality changed. Enable desktop plug-ins to reconnect.';pluginStatus.style.color='#eee9dc';};
 const pluginHost=createRemotePluginHost({onReset:onPluginReset,send:(path,value)=>streamSend(path,value),onState:state=>{pluginStatus.textContent=state.message;pluginStatus.style.color=state.connected?'#a9e7ba':'#ff9ba3';}});
 pluginBox.onchange=async()=>{
  const attempt=++pluginAttempt,connection=generation,session=connectedSession,revision=hostRevision,copyId=currentCopy();
  const current=()=>attempt===pluginAttempt&&pluginBox.checked&&active&&connection===generation&&session===connectedSession&&revision===hostRevision&&copyId===currentCopy();
  pluginHost.disconnect();if(!pluginBox.checked)return;pluginStatus.textContent='Checking desktop plug-in support…';pluginStatus.style.color='#eee9dc';
  try{
   if(!active)throw Error('Connect to your desktop first.');
   if(!currentCopy())throw Error('Connect to your desktop first.');
   const copy=await sessionCopies.readCopy(copyId);if(!current())return;if(copy.base?.session_id!==connectedSession||copy.base?.revision!==hostRevision)throw Error('Sync this copy with the host before enabling plug-ins.');
   if(!same(copy.project.plugins??[],copy.base.plugins??[]))throw Error('This copy has different plug-in settings. Sync or use Load desktop version in Host version history before enabling desktop plug-ins.');
   const unsupported=(copy.project.plugins??[]).some(row=>(copy.project.tracks?.[row.track]||(copy.project.buses?.rows??[]).some(bus=>bus.id===row.track))&&((row.chain??'playback')!=='playback'||!['audio','midi'].includes(copy.project.tracks?.[row.track]?.kind)));
   if(unsupported)throw Error('This preview supports audio and MIDI track inserts only, not bus inserts or input preamps.');
   const capability=await call('plugin-capabilities',{});if(!current())return;
   if(!capability.enabled||!capability.held||capability.session_id!==connectedSession||capability.revision!==hostRevision)throw Error(capability.reason||'Enable the plug-in bridge in the desktop test host.');
   if(quality.value!=='uncompressed'){
    const codecs=await probeRemoteAudioCodecs();if(!current())return;
    if(!codecs[quality.value]||!capability.stream_qualities?.includes(quality.value))throw Error('Opus is unavailable on this connection. Choose Uncompressed.');
   }
   streamSend=createPluginStream({send:(path,value)=>call(path,value),quality:quality.value,packedPcm:capability.packed_pcm===true});
   pluginHost.bind({sessionId:connectedSession,revision:hostRevision,internet:!!relay,batch:capability.max_batch_frames===4096&&capability.max_batch_blocks===4,streamBatch:capability.stream_batch===true});pluginStatus.textContent=relay?'Ready. Encrypted internet plug-in preview connected.':directOrigin?'Ready. Plug-ins are running on this Mac.':'Ready. Desktop plug-in audio is processed by your local host.';pluginStatus.style.color='#a9e7ba';
  }catch(error){if(attempt!==pluginAttempt)return;pluginBox.checked=false;pluginStatus.textContent=error.message;pluginStatus.style.color='#ff9ba3';}
 };
 let token='',directOrigin='',relay=null,relayInvite=null,active=false,connectedSession='',liveHost=false,busy=false,generation=0,progressLabel=null;
 let lastSavedAt=0,backgroundWork=Promise.resolve();
 const background=createBackgroundSync({
  busy:()=>busy,
  tick:async({isCurrent})=>{
   if(!active||!currentCopy())return {status:'waiting',detail:'Connect to your desktop first.'};
   if(Date.now()-lastSavedAt<2500)return {status:'waiting',detail:'Waiting for a pause in editing.'};
   const session=connectedSession,id=currentCopy(),connection=generation;
   const current=()=>isCurrent()&&!busy&&active&&connection===generation&&id===currentCopy();
   backgroundWork=(async()=>{
    let head;
    try{
     const result=await syncSavedCopy({
      readCopy:()=>sessionCopies.readCopy(id),checkpoint,
      getHistory:async()=>{head=await call('history');return head;},send:value=>call('session-update',value),
      persistBase:saveBase,sessionId:session,isCurrent:current,
      followDesktop:liveHost&&applyDesktopProject?{
       isReady:projectEngineStarted,
       read:async()=>{const snapshot=await readDesktop();validateCopyProject(snapshot.project);return snapshot;},
       apply:applyDesktopProject,
      }:null,
     });
     if(result.desktopRevision!==undefined){
      // The loader has committed both project files. Update the catalog even
      // if the pairing was closed while the committed save was finishing.
      await registerDesktopUpdate(id,current);
      if(current())showHistory(head);
     }
     return result;
    }catch(error){
     if(liveHost&&current()&&error.reconnect){disconnect();connectionResult(false,error.message);}
     throw error;
    }
   })();
   return await backgroundWork;
  },
  onState:state=>{
   const captions={disabled:'Off. Use Sync now to share changes.',waiting:'Waiting to sync.',syncing:'Checking for changes…',synced:'Up to date.',offline:'Offline. Edits stay on this device.','needs-review':'Changes need review.',error:'Background sync paused.'};
   const review=liveHost&&state.status==='needs-review';
   send.textContent=review?'Review changes':'Sync now';
   autoStatus.textContent=state.detail||captions[state.status];retryAuto.hidden=state.status!=='error';
  },
 });
 autoBox.onchange=()=>{
  if(autoBox.checked){
   if(!active||!currentCopy()){autoBox.checked=false;say('Connect to your desktop before enabling auto-sync.');return;}
   background.enable();
  }else background.disable();
 };
 retryAuto.onclick=()=>background.retry();
 function say(value){message.textContent=value;}
 function connectionResult(ok,text){connectedBanner.hidden=false;connectedBanner.classList.toggle('connection-failed',!ok);connectedBanner.firstChild.textContent=ok?'✓ CONNECTED TO DESKTOP':'✕ CONNECTION FAILED';nextStep.textContent=text;panel.open=true;connectedBanner.scrollIntoView({block:'nearest'});}
 function setBusy(value){busy=value;for(const control of [connect,open,send,refresh,restore,reopen,backup,exportProject,importButton,copies,historyBox])control.disabled=value;}
 function dismiss(){dialog.close();dialog.replaceChildren();progressLabel=null;}
 dialog.addEventListener('cancel',event=>{if(busy)event.preventDefault();});
 function modal(title,detail){dialog.replaceChildren();element('h2',title,dialog);progressLabel=element('p',detail,dialog);if(!dialog.open)dialog.showModal();}
 function progress(stage,completed,total){if(progressLabel)progressLabel.textContent=`${stage} · ${Math.min(100,Math.round(100*completed/Math.max(total,1)))}%`;}
 async function run(title,action){if(busy)return;setBusy(true);try{await backgroundWork.catch(()=>{});await checkpoint();await action();}catch(error){say(error.message||String(error));if(title==='Connecting')connectionResult(false,error.message||'Please try again.');}finally{if(dialog.open)dismiss();setBusy(false);background.wake();}}
 const call=async(path,value)=>{
  if(!active)throw Error('Connect to your desktop first. Local copies work without a connection.');
  if(relay)return path==='status'?{available:true}:relay.request(path,value,{onProgress:progress});
  let response;
  try {
   response=await fetch((directOrigin||'/host-bridge')+'/'+path,{
    method:value?'POST':'GET',headers:{Authorization:'Bearer '+token,...(value?{'Content-Type':'application/json'}:{})},
    body:value?JSON.stringify(value):undefined,signal:AbortSignal.timeout(path==='session-update'?65000:path==='session'?45000:5000),
    ...(directOrigin?{mode:'cors',credentials:'omit',redirect:'error',targetAddressSpace:'loopback'}:{}),
   });
  } catch(error) {
   if(directOrigin&&path==='status')throw Error('Keep Mirror open and hosting, then allow this site to connect to apps on this device if your browser asks.');
   throw error;
  }
  if(directOrigin&&(response.status===401||response.status===403)){
   const error=Error('Choose Open Web DAW on This Mac again in Mirror desktop.');error.reconnect=true;throw error;
  }
  if(!response.ok)throw Error('Desktop host unavailable. Your local copy is unchanged.');return response.json();
 };
 function updateHostRevision(revision){
  if(hostRevision!==revision&&pluginBox.checked){pluginAttempt++;pluginBox.checked=false;pluginHost.disconnect();}
  hostRevision=revision;
 }
 function showHistory(state){
  updateHostRevision(state.revision);connectedSession=state.session_id;historyBox.replaceChildren();
  for(const revision of state.history??[]){const option=element('option',`Revision ${revision.revision} · ${revision.origin} · ${new Date(revision.created_ms).toLocaleString()}`,historyBox);option.value=String(revision.revision);}
 }
 async function refreshHistory(expected=generation){
  const state=await call('history');
  if(expected!==generation||!active)throw Error('Desktop connection changed.');
  if(connectedSession&&state.session_id!==connectedSession)throw Error('Host session changed. Reconnect before syncing.');
  showHistory(state);
  return state;
 }
 async function refreshCopies(){
  const selected=copies.value||currentCopy();
  const rows=await sessionCopies.listCopies();copies.replaceChildren();
  if(!rows.length){const empty=element('option','No saved host copies yet',copies);empty.value='';}
  for(const row of rows){const option=element('option',`${row.label}${row.id===currentCopy()?' (open)':''} · ${new Date(row.lastSaved).toLocaleString()}`,copies);option.value=row.id;}
  if(rows.some(row=>row.id===selected))copies.value=selected;
 }
 async function savedCurrent(){
  const saved=await checkpoint(),id=currentCopy();
  if(!id)throw Error('Connect to your desktop first.');
  const copy=await sessionCopies.readCopy(id);await sessionCopies.registerCopy(id);return {copy,checkpointRevision:saved?.revision};
 }
 async function registerDesktopUpdate(id,isCurrent){
  try{await sessionCopies.registerCopy(id);}catch{if(isCurrent())say('Desktop changes synced. Reload Mirror if this project is missing from your saved list.');}
 }
 function navigate(id,keepConnection=true){
  const url=new URL(location);url.searchParams.set('host-session',id);
  if(keepConnection&&relayInvite&&!local)url.hash=new URLSearchParams({...relayInvite,resume:'1'}).toString();
  else url.hash=keepConnection?localContinuation(location.href,token):'';
  location.assign(url);
 }
 async function readDesktop(){
  const envelope=await call('session');
  if(envelope?.session_id!==connectedSession)throw Error('Desktop project changed. Connect again to open it.');
  return envelope;
 }
 function disconnect(){pluginAttempt++;pluginBox.checked=false;pluginHost.disconnect();hostRevision=null;liveHost=false;autoNote.textContent='Changes from both devices pause for review.';connectedBanner.hidden=true;connectLocation.hidden=true;qualityLabel.hidden=false;qualityNote.hidden=false;panel.classList.remove('is-connected');background.disable();autoBox.checked=false;generation++;active=false;token='';directOrigin='';relay?.close();relay=null;relayInvite=null;connectedSession='';historyBox.replaceChildren();connect.textContent='Connect';say('Disconnected. Your saved local copies remain available.');}
 function connectDesktop(resuming=false){if(active){disconnect();return;}connectedBanner.hidden=false;connectedBanner.classList.remove('connection-failed');connectedBanner.firstChild.textContent='CONNECTING…';nextStep.textContent='Checking the desktop connection…';panel.open=true;return run('Connecting',async()=>{
  if(active){disconnect();return;}
  const operation=++generation,value=input.value;
  const url=new URL(value);
  const overInternet=url.protocol==='https:';
  const localLink=overInternet?null:parseLocalPairingLink(value,location.href);
  const invite=overInternet?parsePairingLink(value):null;
  if(overInternet){
   if(!(await webAccount.requireSignIn())){say('Sign in above, then connect. Your pairing link is still here.');connectionResult(false,'Sign in to your Mirror account, then click Connect again.');return;}
  }else if(!localLink)throw Error('Use the pairing link from Mirror desktop.');
  if(operation!==generation)return;
  modal('Connecting','Checking the desktop connection…');
  const newRelay=overInternet?await connectRelay(value):null;
  if(operation!==generation){newRelay?.close();return;}
  relay=newRelay;relayInvite=invite;input.value='';token=localLink?.token??'';directOrigin=localLink?.directOrigin??'';active=true;
  try{
   const status=await call('status');
   if(operation!==generation)return;
   if(!status.available)throw Error('Host session is not ready');
   const head=await refreshHistory(operation);
   liveHost=Boolean(!relay&&(directOrigin||local)&&head.live_editing===true);
   const selected=await pairProject({
    copies:sessionCopies,currentId:currentCopy(),head,resuming:resuming||liveHost,
    readDesktop:()=>{modal('Opening desktop project','Preparing your project on this device…');return readDesktop();},
    isCurrent:()=>active&&operation===generation,
   });
   if(selected.id!==currentCopy()){navigate(selected.id);return;}
   connect.textContent='Disconnect';panel.classList.add('is-connected');
   if(directOrigin||liveHost){autoBox.checked=true;background.enable();}
   if(liveHost)autoNote.textContent='Desktop and browser share changes when idle. If both have edits, Mirror asks you to review them.';
   say('Playback and editing run on this device.');
   connectionResult(true,liveHost?'Your desktop project is connected. Use Start Mirror if the workstation is closed.':selected.desktopChanged?
    'Your changes are saved here. Use Sync now to review the newer desktop version.':
    'Your desktop project is ready. Use Start Mirror if the workstation is closed.');
   if(directOrigin){
    quality.value='uncompressed';qualityLabel.hidden=true;qualityNote.hidden=true;
    connectLocation.hidden=false;connectLocation.textContent='Same Mac connection. Plug-in audio stays on this device.';
   }
  }catch(error){
   if(operation!==generation)return;
   disconnect();input.value=value;throw error;
  }
 });}
 connect.onclick=()=>connectDesktop();
 open.onclick=()=>run('Loading desktop version',async()=>{
  modal('Loading desktop version','Preparing a fresh version. Your previous work stays on this device.');
  navigate(await saveDesktopProject(sessionCopies,await readDesktop()));
 });
 async function saveBase(id,base){const store=await openSaves(id==='1'?'mirror-host-preview':'mirror-host-preview-'+id);try{await store.write([{path:BASE_PATH,bytes:encode(base)}]);}finally{store.close?.();}await sessionCopies.registerCopy(id);}
 async function sendProject(copy,project,revision,{newCopy=false}={}){
  const result=await call('session-update',{revision,session_id:copy.base.session_id,project});
  if(!result.ok)throw Error(result.error||'Update rejected. Your local copy is unchanged.');
  const base={revision:result.revision,session_id:result.session_id,plugins:project.plugins??[],project};
  if(newCopy){const id=await sessionCopies.createCopy({project,base,label:'Combined session'});navigate(id);}
  else{await saveBase(copy.id,base);await refreshHistory();await refreshCopies();say('Host updated to revision '+result.revision);if(autoBox.checked&&background.snapshot().paused)background.retry();}
 }
 async function reviewMerge(copy,remote){
  if(!copy.base.project)throw Error('This older copy has no merge base. Download a backup, then use Load desktop version in Host version history before combining edits.');
  const choices=Object.create(null);
  return new Promise(resolve=>{
   function render(){
    const plan=mergeProjects(copy.base.project,copy.project,remote.project,{choices});
    dialog.replaceChildren();element('h2','Review changes from both devices',dialog);
    element('p',plan.conflicts.length?'Choose which version to keep for each conflict. Independent changes are preserved.':'The changes affect different parts of the project and can be combined.',dialog);
    const list=element('div',undefined,dialog,'sync-conflicts');
    for(const conflict of plan.conflicts){
     const field=element('fieldset',undefined,list);element('legend',conflictLabel(conflict.path,copy.project),field);
     element('p',conflict.detail||(conflict.reason==='deleted_and_changed'?'One device removed this while the other changed it.':'Both devices changed this.'),field,'sync-note');
     for(const side of ['local','remote']){
      const label=element('label',undefined,field),radio=element('input',undefined,label);radio.type='radio';radio.name='conflict-'+conflict.path;radio.value=side;radio.checked=choices[conflict.path]===side;
      element('span',side==='local'?'This device':'Desktop host',label);element('pre',boundedValue(conflict[side]),label);
      radio.onchange=()=>{choices[conflict.path]=side;render();};
     }
    }
    const row=element('div',undefined,dialog,'sync-row');const commit=element('button','Send combined version',row);commit.disabled=!plan.clean;
    const cancel=element('button','Keep working without syncing',row);
    cancel.onclick=()=>resolve(null);
    commit.onclick=()=>resolve(plan.project);
   }
   render();
  });
 }
 send.onclick=()=>run('Syncing',async()=>{
  modal('Syncing','Saving your latest changes…');const {copy,checkpointRevision}=await savedCurrent();
  if(!copy.base)throw Error('This is a standalone backup. It is not linked to a desktop host.');
  if(copy.base.session_id!==connectedSession)throw Error('This copy belongs to a different host session. Reconnect to its desktop host.');
  const remote=await readDesktop();
  if(remote.session_id!==copy.base.session_id)throw Error('Host session changed. Reconnect first.');
  if(copy.base.project&&equalProjectState(copy.project,copy.base.project)){
   if(remote.revision===copy.base.revision){say('Both devices are up to date.');return;}
   if(liveHost){
    const loadVersion='Choose Load desktop version in Host version history.';
    if(!applyDesktopProject){say(loadVersion);return;}
    if(!projectEngineStarted()){say('Start Mirror to receive this update, or choose Load desktop version in Host version history.');return;}
    if(remote.revision<copy.base.revision){say('The desktop has an earlier version. '+loadVersion);return;}
    const connection=generation;
    const current=()=>active&&connection===generation&&copy.id===currentCopy();
    validateCopyProject(remote.project);
    const result=await applyDesktopSnapshot({remote,expectedRevision:checkpointRevision,apply:applyDesktopProject,isCurrent:current});
    if(result.desktopRevision!==undefined){
     say(result.detail);await registerDesktopUpdate(copy.id,current);
     if(current())updateHostRevision(result.desktopRevision);
    }else if(current()){
     const retry=result.status==='waiting'&&autoBox.checked?' Mirror will retry automatically.':'';
     say(result.reason==='unsupported'?loadVersion:result.detail+retry);
    }
    if(current()&&autoBox.checked&&background.snapshot().paused&&result.status!=='needs-review')background.retry();
    return;
   }
   navigate(await saveDesktopProject(sessionCopies,remote));return;
  }
  if(!same(remote.project.plugins??[],copy.base.plugins??[]))throw Error('Desktop plug-in state changed. Keep a backup and use Load desktop version in Host version history.');
  // Reject unsupported plugin edits; never silently strip them from a save.
  if(!same(copy.project.plugins??[],copy.base.plugins??[]))throw Error('This copy contains plug-in changes that cannot be synced yet. Download a backup to keep all your work.');
  if(remote.revision===copy.base.revision){await sendProject(copy,copy.project,remote.revision);return;}
  const merged=await reviewMerge(copy,remote);
  if(!merged){say('Sync cancelled. Both versions are unchanged.');return;}
  modal('Sending combined version','Saving both devices’ changes as a new host revision…');
  await sendProject(copy,merged,remote.revision,{newCopy:true});
 });
 refresh.onclick=()=>run('Refreshing history',async()=>{await refreshHistory();say('Host history refreshed.');});
 restore.onclick=()=>run('Restoring host version',async()=>{
  if(!historyBox.value)return;
  const revision=Number(historyBox.value),state=await refreshHistory();
  if(!confirm(`Restore revision ${revision} on the host? Its current version stays in history. Your local copy will stay unchanged.`))return;
  modal('Restoring host version','Saving a new revision on the desktop…');
  const result=await call('session-update',{revision:state.revision,session_id:state.session_id,restore_revision:revision});
  if(!result.ok)throw Error(result.error||'Restore rejected');
  await refreshHistory();say(`Host restored as revision ${result.revision}. Use Sync now to bring that version here.`);
 });
 reopen.onclick=()=>run('Opening saved copy',async()=>{if(!copies.value)return;await checkpoint();await sessionCopies.readCopy(copies.value);navigate(copies.value,false);});
 function downloadFile(text,name){const blob=new Blob([text],{type:'application/json'}),url=URL.createObjectURL(blob),a=element('a');a.href=url;a.download=name;a.click();setTimeout(()=>URL.revokeObjectURL(url),1000);}
 async function currentProject(){await checkpoint();const store=await openSaves(sessionStoreName());try{const file=await store.read(PROJECT_PATH);if(!file)throw Error('Start Mirror and create a project first.');return validateCopyProject(JSON.parse(new TextDecoder().decode(file)));}finally{store.close?.();}}
 exportProject.onclick=()=>run('Exporting project',async()=>{const project=await currentProject();downloadFile(JSON.stringify(project),'Mirror-project.wormwood');say('Project exported. Open this .wormwood file in desktop Mirror.');});
 backup.onclick=()=>run('Preparing backup',async()=>{
  if(copies.value===currentCopy())await checkpoint();
  const text=copies.value?await sessionCopies.exportCopy(copies.value):serializeCopyBackup({project:await currentProject()});
  downloadFile(text,`mirror-session-${new Date().toISOString().slice(0,10)}.mirror-session.json`);say('Backup downloaded. It contains project data, so keep it somewhere private.');
 });
 importButton.onclick=()=>{if(!busy)fileInput.click();};
 fileInput.onchange=()=>run('Importing backup',async()=>{
  const file=fileInput.files?.[0];fileInput.value='';if(!file)return;
  if(file.size>128*1024*1024+8192)throw Error('Backup exceeds the 128 MiB limit.');
  const id=await sessionCopies.importCopy(await file.text());await refreshCopies();copies.value=id;say('Backup imported as a new local copy. Open it when you are ready.');
 });
 let previousAccount=null;
 accountChanged=state=>{if(state.loading||state.error)return;if(previousAccount&&previousAccount!==state.account&&relay)disconnect();previousAccount=state.account;};
 addEventListener('pagehide',()=>{disconnect();background.stop();webAccount.destroy();},{once:true});
 (async()=>{try{if(currentCopy())await sessionCopies.registerCopy(currentCopy());await refreshCopies();}catch(error){say(error.message);}})();
 const pairing=localPairingState(location.href);
 if(pairing){input.value=pairing.link;history.replaceState(null,'',location.pathname+location.search);panel.open=true;say(local?'Local test host is ready. Click Connect.':'Pairing link loaded. Click Connect to use the desktop host on this Mac.');if(pairing.resume)queueMicrotask(()=>connectDesktop(true));}
 if(location.hash.startsWith('#host=')){
  const resume=currentCopy()&&new URLSearchParams(location.hash.slice(1)).get('resume')==='1';
  input.value=location.href;history.replaceState(null,'',location.pathname+location.search);
  panel.open=true;say('Pairing link loaded. Connect to open your desktop project.');
  if(resume)queueMicrotask(()=>connectDesktop(true));
 }
 return {usesDirectHost(){return directOrigin!==''&&active;},pluginPreparationFrames(){return pluginHost.isEnabled()?1024:128;},async processPlugin(packet){return pluginHost.process(packet);},processPlugins(packets){return pluginHost.processMany(packets);},supportsPluginBatch(){return pluginHost.supportsBatch();},openAccount(){webAccount.open();},saved(files){if(files.some(file=>file.path===PROJECT_PATH))lastSavedAt=Date.now();}};
}
