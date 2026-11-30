import {equalProjectState} from './SyncCycle.mjs';

// Keep the browser's working copy selected when it has edits. A newer desktop
// snapshot gets its own store so neither a tab nor an old bookmark loses data.
export async function pairProject({copies,currentId,head,readDesktop,isCurrent,resuming=false}) {
 if(typeof head?.session_id!=='string'||!Number.isSafeInteger(head.revision)||head.revision<0)
  throw Error('The desktop returned invalid project information.');
 const verify=()=>{if(!isCurrent())throw Error('Desktop connection changed.');};
 verify();
 const current=currentId?await copies.readCopy(currentId):null;
 verify();
 let saved=current?.base?.session_id===head.session_id?current:null;
 if(!saved){
  const entry=(await copies.listCopies()).find(row=>row.session_id===head.session_id);
  verify();
  if(entry)saved=await copies.readCopy(entry.id);
  verify();
  if(saved?.base?.session_id!==head.session_id)saved=null;
 }
 if(saved&&(saved.base.revision>=head.revision||(resuming&&saved.id===currentId)
   ||!saved.base.project||!equalProjectState(saved.project,saved.base.project))){
  return {id:saved.id,desktopChanged:saved.base.revision!==head.revision};
 }
 const snapshot=await readDesktop();
 verify();
 if(snapshot?.session_id!==head.session_id||!Number.isSafeInteger(snapshot.revision)||snapshot.revision<head.revision)
  throw Error('The desktop project changed. Connect again to open it.');
 const id=await saveDesktopProject(copies,snapshot);
 verify();
 return {id,desktopChanged:false};
}

export function saveDesktopProject(copies,snapshot) {
 const project=snapshot.project;
 return copies.createCopy({
  project, label:'Desktop session',
  base:{revision:snapshot.revision,session_id:snapshot.session_id,plugins:project.plugins??[],project},
 });
}
