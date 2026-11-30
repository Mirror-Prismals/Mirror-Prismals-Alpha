// Isolated real-browser checks for opt-in background sending. No account used.
const {chromium}=require('../browser/runtime/node_modules/playwright');
const {spawn}=require('node:child_process');
const fs=require('node:fs'),os=require('node:os'),path=require('node:path'),assert=require('node:assert/strict');
const sleep=ms=>new Promise(resolve=>setTimeout(resolve,ms));
(async()=>{
 const root=path.resolve(__dirname,'../..'),tmp=fs.mkdtempSync(path.join(os.tmpdir(),'mirror-background-check-'));fs.chmodSync(tmp,0o700);
 const project=path.join(tmp,'project.wormwood');fs.copyFileSync(path.join(root,'output/session-host/test-session.wormwood'),project);
 const env={...process.env,WORMWOOD_REMOTE_PORT:'18749',WORMWOOD_OUTPUT_ROOT:tmp};delete env.MIRROR_SYNC_RELAY;
 const native=spawn(process.env.MIRROR_TEST_ENGINE||path.join(root,'target/release/wormwood'),['--session-sync-host',project,'--seconds','300'],{env,stdio:['ignore','pipe','pipe']});let log='',browser,page;native.stderr.on('data',b=>{log+=b;});native.stdout.resume();
 async function until(fn,seconds=30){const end=Date.now()+seconds*1000;while(Date.now()<end){const value=await fn();if(value)return value;await sleep(200);}throw Error('Background integration condition timed out');}
 try{
  const link=(await until(()=>log.match(/http:\/\/127\.0\.0\.1:18749\/#[a-f0-9]{48}/)))[0],token=link.split('#')[1];
  const host=async(endpoint,body)=>{const r=await fetch('http://127.0.0.1:18749/'+endpoint,{method:body?'POST':'GET',headers:{Authorization:'Bearer '+token,...(body?{'Content-Type':'application/json'}:{})},body:body?JSON.stringify(body):undefined});assert(r.ok);return r.json();};
  browser=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:true});const context=await browser.newContext({viewport:{width:1280,height:800}});page=await context.newPage();let audioRequests=0;page.on('request',r=>{if(r.url().endsWith('/audio'))audioRequests++;});
  const boot=async()=>{await page.locator('#start-button').click();await page.waitForFunction(()=>globalThis.mirrorStatus?.frame?.sprites>20,{},{timeout:120000});await page.waitForTimeout(1500);};
  const connect=async()=>{const panel=page.locator('.session-sync');if(!await panel.evaluate(n=>n.open))await page.getByText('Session sync',{exact:true}).click();await page.getByPlaceholder('Paste local pairing link').fill(link);await page.getByRole('button',{name:'Connect',exact:true}).click();};
  const addTrack=async()=>{await page.mouse.move(145,251);await page.mouse.down();await page.waitForTimeout(200);await page.mouse.move(610,420,{steps:18});await page.waitForTimeout(200);await page.mouse.up();};
  await page.goto('http://127.0.0.1:8770/');await boot();await connect();
  await page.waitForURL(u=>u.searchParams.has('host-session'),{timeout:30000});
  await boot();await connect();await page.getByRole('button',{name:'Disconnect',exact:true}).waitFor();
  const url=page.url();assert.equal(await page.getByRole('checkbox',{name:'Auto-sync edits'}).isChecked(),false);
  await addTrack();await page.getByRole('checkbox',{name:'Auto-sync edits'}).check();
  await until(async()=>Object.keys((await host('session')).project.tracks).length===2,40);
  assert.equal(page.url(),url);assert.equal(await page.locator('dialog[open]').count(),0);console.log('Opt-in background edit reached host without a dialog or reload');
  await context.setOffline(true);await addTrack();await sleep(17000);assert.equal(Object.keys((await host('session')).project.tracks).length,2);
  await context.setOffline(false);await until(async()=>Object.keys((await host('session')).project.tracks).length===3,40);
  assert.equal(page.url(),url);console.log('Offline edits sent after reconnection');
  const before=await host('session'),remote=structuredClone(before.project);remote.tracks['host-midi'].gain=0.65;
  assert.equal((await host('session-update',{revision:before.revision,session_id:before.session_id,project:remote})).ok,true);
  await until(async()=>/desktop has changes/i.test(await page.locator('.session-sync').innerText()),35);
  const paused=await host('session');await addTrack();await sleep(17000);assert.equal((await host('session')).revision,paused.revision);
  assert.equal(await page.locator('dialog[open]').count(),0);console.log('Desktop change paused sending without replacing local edits');
  await page.getByRole('checkbox',{name:'Auto-sync edits'}).uncheck();
  await page.getByRole('button',{name:'Sync now',exact:true}).click();await page.getByRole('heading',{name:'Review changes from both devices'}).waitFor();
  await page.getByRole('button',{name:'Send combined version'}).click();await page.waitForURL(u=>u.href!==url);
  const merged=await host('session');assert.equal(merged.project.tracks['host-midi'].gain,0.65);assert.equal(Object.keys(merged.project.tracks).length,4);
  const report={optInDefaultOff:true,automaticSend:true,offlineReconnect:true,remoteChangePauses:true,manualMergePreservesBoth:true,noNavigationDuringBackground:true,noBackgroundDialogs:true,desktopAudioRequests:audioRequests};assert.equal(audioRequests,0);
  fs.writeFileSync(path.join(root,'output/session-host/background-sync-check.json'),JSON.stringify(report,null,2)+'\n');await page.screenshot({path:path.join(root,'output/session-host/background-sync.png')});console.log(JSON.stringify(report));
 }catch(error){try{await page?.screenshot({path:path.join(root,'output/session-host/background-sync-failure.png')});}catch{}throw error;}
 finally{await browser?.close();if(native.exitCode===null){native.kill('SIGTERM');await Promise.race([new Promise(r=>native.once('exit',r)),sleep(3000)]);}if(native.exitCode===null)native.kill('SIGKILL');fs.rmSync(tmp,{recursive:true,force:true});}
})().catch(error=>{console.error(error);process.exitCode=1;});
