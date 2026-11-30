// Real SleepHost path; a human/CUA closes only its isolated black host window.
const {spawn}=require('node:child_process');
const fs=require('node:fs'),path=require('node:path'),os=require('node:os'),assert=require('node:assert/strict');
const wait=ms=>new Promise(r=>setTimeout(r,ms));
(async()=>{
 const root=path.resolve(__dirname,'../..'),tmp=fs.mkdtempSync(path.join(os.tmpdir(),'mirror-sleep-return-'));fs.chmodSync(tmp,0o700);
 const user=path.join(tmp,'USER');fs.mkdirSync(path.join(user,'Workstation'),{recursive:true});
 const current=path.join(user,'Workstation/Current.wormwood');fs.copyFileSync(path.join(root,'output/session-host/test-session.wormwood'),current);
 const engine=process.env.MIRROR_TEST_ENGINE||path.join(root,'output/macos-sync-workspace-preview/Mirror.app/Contents/MacOS/wormwood-engine');
 const assets=path.join(tmp,'assets');fs.mkdirSync(assets);for(const name of ['BaseSystem','Procedures','Mods','Art','Themes','Project.json']){const source=path.join(root,name);if(fs.existsSync(source))fs.symlinkSync(source,path.join(assets,name));}
 fs.cpSync(path.join(root,'Systems'),path.join(assets,'Systems'),{recursive:true});const contractPath=path.join(assets,'Systems/AudioWorkstationSystem.json'),contract=JSON.parse(fs.readFileSync(contractPath));contract.entry_steps.push('SleepHost');fs.writeFileSync(contractPath,JSON.stringify(contract));
 const env={...process.env,WORMWOOD_ASSET_ROOT:assets,WORMWOOD_USER_ROOT:user,WORMWOOD_OUTPUT_ROOT:tmp,WORMWOOD_REMOTE_PORT:'18759'};delete env.MIRROR_SYNC_RELAY;
 const child=spawn(engine,['--inspect-mod-system','AudioWorkstationSystem.SleepHost'],{env,stdio:['ignore','pipe','pipe']});let log='',output='';child.stderr.on('data',b=>log+=b);child.stdout.on('data',b=>output+=b);
 try{
  let pairing;for(let i=0;i<300;i++){pairing=log.match(/http:\/\/127\.0\.0\.1:18759\/#([a-f0-9]{48})/);if(pairing)break;if(child.exitCode!==null)throw Error('SleepHost exited: '+output+' '+log.replace(/#[a-f0-9]{48}/g,'#[redacted]'));await wait(100);}
  assert(pairing,'SleepHost did not start');
  const request=async(endpoint,body)=>{const r=await fetch('http://127.0.0.1:18759/'+endpoint,{method:body?'POST':'GET',headers:{Authorization:'Bearer '+pairing[1],...(body?{'Content-Type':'application/json'}:{})},body:body?JSON.stringify(body):undefined});assert(r.ok);return r.json();};
  const initial=await request('session'),edited=structuredClone(initial.project);edited.tracks['host-midi'].name='Accepted while sleeping';edited.clips['host-clip'].gain=0.37;
  const result=await request('session-update',{session_id:initial.session_id,revision:initial.revision,project:edited});assert.equal(result.ok,true);
  assert.equal(JSON.parse(fs.readFileSync(current)).tracks['host-midi'].name,'Host test');
  console.log('SleepHost edited successfully. Close the isolated black Mirror host screen to continue.');
  await Promise.race([new Promise((resolve,reject)=>child.once('exit',code=>code===0?resolve():reject(Error('SleepHost exited with code '+code)))),wait(180000).then(()=>{throw Error('Timed out waiting for normal host-screen return');})]);
  const saved=JSON.parse(fs.readFileSync(current));assert.deepEqual(saved,edited);
  const report={actualSleepHost:true,acceptedHostRevision:result.revision,sourceUnchangedWhileHosting:true,currentProjectSavedOnReturn:true,trackName:saved.tracks['host-midi'].name};
  fs.writeFileSync(path.join(root,'output/session-host/sleep-host-return-check.json'),JSON.stringify(report,null,2)+'\n');console.log(JSON.stringify(report));
 }finally{if(child.exitCode===null){child.kill('SIGTERM');await Promise.race([new Promise(r=>child.once('exit',r)),wait(1000)]);}fs.rmSync(tmp,{recursive:true,force:true});}
})().catch(e=>{console.error(e);process.exitCode=1;});
