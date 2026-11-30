// One background sync transaction. A live foreground desktop revision can
// advance a clean browser only through its guarded project loader. Browser
// uploads still compare-and-swap the desktop revision before accepting edits.

export function equalProjectState(a,b,depth=0) {
 if(a===b)return true;
 if(depth>128||a===null||b===null||typeof a!=='object'||typeof b!=='object'||Array.isArray(a)!==Array.isArray(b))return false;
 // Dense PCM arrays can contain millions of samples. Walk them in place,
 // without allocating a key list or pending tuple for every sample.
 if(Array.isArray(a)) {
  if(a.length!==b.length)return false;
  for(let i=0;i<a.length;i++)if(!equalProjectState(a[i],b[i],depth+1))return false;
  return true;
 }
 const keys=Object.keys(a);
 if(keys.length!==Object.keys(b).length)return false;
 for(const key of keys)if(!Object.hasOwn(b,key)||!equalProjectState(a[key],b[key],depth+1))return false;
 return true;
}
const waiting=(detail='Background sync paused.')=>({status:'waiting',detail});
const review=detail=>({status:'needs-review',detail});
const synced=detail=>({status:'synced',detail});
const reviewDesktop=()=>review('The desktop has changes to review. Your browser work is saved here.');
const reviewBoth=()=>review('Desktop and browser both have changes. Review both versions to sync.');
function validRevision(value){return Number.isSafeInteger(value)&&value>=0;}
function checkHost(copy,sessionId) {
 if(!copy?.base)return review('This local copy is not linked to a desktop host.');
 if(copy.base.session_id!==sessionId)throw Error('This local copy belongs to a different desktop session. Reconnect to its host.');
 if(!validRevision(copy.base.revision))throw Error('This copy has invalid host revision information.');
 if(!copy.base.project)return review('This older copy has no merge base. Open a fresh host copy before enabling background send.');
 if(!equalProjectState(copy.project?.plugins??[],copy.base.plugins??[]))return review('This copy contains plug-in changes that cannot be synced yet. Download a backup to keep all your work.');
 if(!equalProjectState(copy.base.project.plugins??[],copy.base.plugins??[]))return review('This copy has inconsistent plug-in history. Keep a backup and open a fresh host copy.');
 return null;
}

export async function applyDesktopSnapshot({remote,expectedRevision,apply,isCurrent}) {
 if(!validRevision(expectedRevision))return {...reviewDesktop(),reason:'unsupported'};
 if(!validRevision(remote?.revision)||typeof remote.session_id!=='string')throw Error('The desktop returned invalid project information. Reconnect before syncing.');
 const base={session_id:remote.session_id,revision:remote.revision,plugins:remote.project.plugins??[],project:remote.project};
 const result=await apply({project:remote.project,expectedRevision,base,isCurrent});
 // The worker acknowledges only after writing the project and base together.
 if(result?.applied===true)return {...synced('Desktop changes synced here.'),desktopRevision:remote.revision};
 if(result?.reason==='busy')return waiting('Desktop update ready. Waiting for a pause in playback or editing.');
 if(result?.reason==='changed')return reviewBoth();
 if(result?.reason==='unsupported')return {...reviewDesktop(),reason:'unsupported'};
 throw Error('Mirror could not apply the desktop update. Review both versions before syncing.');
}

export async function syncSavedCopy({readCopy,checkpoint,getHistory,send,persistBase,followDesktop,sessionId,isCurrent=()=>true}) {
 if(!isCurrent())return waiting();
 const initial=await readCopy();
 if(!isCurrent())return waiting();
 const problem=checkHost(initial,sessionId);if(problem)return problem;
 const history=await getHistory();
 if(!isCurrent())return waiting();
 if(history?.session_id!==sessionId)throw Error('The desktop host session changed. Reconnect before syncing.');
 if(!validRevision(history.revision))throw Error('The desktop host returned invalid revision information.');
 if(history.revision<initial.base.revision)return review('The desktop has an earlier version. Review both versions before syncing.');
 const desktopChanged=history.revision!==initial.base.revision;
 const browserChanged=!equalProjectState(initial.project,initial.base.project);
 if(desktopChanged){
  if(browserChanged)return reviewBoth();
  if(history.live_editing!==true||!followDesktop)return reviewDesktop();
  if(!followDesktop.isReady())return waiting('Start Mirror to receive the desktop update.');
 }else if(!browserChanged)return synced('Your saved edits are synced.');

 // An unchanged poll doesn't need a checkpoint. Before a transfer the engine
 // must flush its own latest state and return its document revision if supported.
 if(!isCurrent())return waiting();
 let checkpointResult;
 try { checkpointResult=await checkpoint(); }
 catch(error) {
  if(typeof error?.message==='string'&&error.message.startsWith('Stop recording/export and finish freezing before saving or opening a project'))
   return waiting('Waiting for recording, export or freezing to finish.');
  throw error;
 }
 if(!isCurrent())return waiting();
 const latest=await readCopy();
 if(!isCurrent())return waiting();
 const latestProblem=checkHost(latest,sessionId);if(latestProblem)return latestProblem;
 if(latest.id!==initial.id||latest.base.revision!==initial.base.revision||!equalProjectState(latest.base.project,initial.base.project))
  return review('The browser version changed during the sync check. Review both versions before syncing.');
 if(desktopChanged){
  if(!equalProjectState(latest.project,latest.base.project))return reviewBoth();
  if(!validRevision(checkpointResult?.revision))return reviewDesktop();
  const remote=await followDesktop.read();
  if(!isCurrent())return waiting();
  if(remote?.session_id!==sessionId||!validRevision(remote.revision))throw Error('The desktop returned invalid project information. Reconnect before syncing.');
  if(remote.revision!==history.revision)return waiting('The desktop is still updating. Checking again shortly.');
  return applyDesktopSnapshot({remote,expectedRevision:checkpointResult.revision,apply:followDesktop.apply,isCurrent});
 }
 if(equalProjectState(latest.project,latest.base.project))return synced('Your saved edits are synced.');
 const project=structuredClone(latest.project);
 if(!isCurrent())return waiting();
 const result=await send({revision:latest.base.revision,session_id:sessionId,project});
 if(history.live_editing===true&&result?.ok===false&&result.retryable===true)return waiting('Desktop is busy. Changes will sync when it is idle.');
 if(result?.ok===false)return review(result.error||'The desktop changed before these edits arrived. Review both versions before sending again.');
 if(result?.ok!==true||result.session_id!==sessionId||!validRevision(result.revision)
    ||result.revision<latest.base.revision||result.revision>latest.base.revision+1)
  throw Error('The desktop returned an invalid commit receipt. Refresh the session before retrying.');

 // Once accepted, record the receipt even if the user disabled background send
 // while the request was in flight. Never replace Current.wormwood here: the
 // running local engine may already contain further unsent edits.
 await persistBase(latest.id,{session_id:sessionId,revision:result.revision,plugins:project.plugins??[],project});
 return synced('Saved edits sent to desktop revision '+result.revision+'.');
}
