// Isolated browser + native integration. Never uses a customer's project/account.
const {chromium}=require('../browser/runtime/node_modules/playwright');
const {spawn}=require('node:child_process');
const fs=require('node:fs'),os=require('node:os'),path=require('node:path'),assert=require('node:assert/strict');
const sleep=ms=>new Promise(resolve=>setTimeout(resolve,ms));
(async()=>{
 const root=path.resolve(__dirname,'../..'),tmp=fs.mkdtempSync(path.join(os.tmpdir(),'mirror-sync-workspace-'));fs.chmodSync(tmp,0o700);
 const project=path.join(tmp,'project.wormwood');fs.copyFileSync(path.join(root,'output/session-host/test-session.wormwood'),project);
 const native=spawn(process.env.MIRROR_TEST_ENGINE||path.join(root,'target/release/wormwood'),['--session-sync-host',project,'--seconds','480'],{env:{...process.env,WORMWOOD_REMOTE_PORT:'18749',WORMWOOD_OUTPUT_ROOT:tmp,MIRROR_SYNC_RELAY:''},stdio:['ignore','pipe','pipe']});
 let log='',browser,debugPage;native.stderr.on('data',chunk=>{log+=chunk;});native.stdout.resume();
 async function until(fn){for(let i=0;i<300;i++){const result=fn();if(result)return result;await sleep(100);}throw Error('Test host did not start');}
 try{
  const pairing=(await until(()=>log.match(/http:\/\/127\.0\.0\.1:18749\/#[a-f0-9]{48}/)))[0],token=pairing.split('#')[1];
  const host=async(endpoint,body)=>{const response=await fetch('http://127.0.0.1:18749/'+endpoint,{method:body?'POST':'GET',headers:{Authorization:'Bearer '+token,...(body?{'Content-Type':'application/json'}:{})},body:body?JSON.stringify(body):undefined});assert(response.ok);return response.json();};
  browser=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:true});
  const context=await browser.newContext({viewport:{width:1280,height:800},acceptDownloads:true});let page=await context.newPage(),audioRequests=0;debugPage=page;
  context.on('request',request=>{if(request.url().endsWith('/audio'))audioRequests++;});
  async function boot(){await page.locator('#start-button').click();await page.waitForFunction(()=>globalThis.mirrorStatus?.frame?.sprites>20,{},{timeout:120000});await page.waitForTimeout(1500);}
  async function connect(){const details=page.locator('.session-sync');if(!await details.evaluate(node=>node.open))await page.getByText('Session sync',{exact:true}).click();await page.getByPlaceholder('Paste local pairing link').fill(pairing);await page.getByRole('button',{name:'Connect',exact:true}).click();}
  async function pair(){await connect();await page.getByRole('button',{name:'Disconnect',exact:true}).waitFor({timeout:15000});}
  async function addTrack(){await page.mouse.move(145,251);await page.mouse.down();await page.waitForTimeout(200);await page.mouse.move(610,420,{steps:18});await page.waitForTimeout(200);await page.mouse.up();}
  await page.goto('http://127.0.0.1:8770/');await boot();await connect();
  await page.waitForURL(url=>url.searchParams.has('host-session'),{timeout:30000});await boot();await pair();
  await addTrack();
  // No timer for the old periodic save. The explicit checkpoint must capture it.
  await page.getByRole('button',{name:'Sync now',exact:true}).click();
  await page.getByText('Host updated to revision 1',{exact:true}).waitFor({timeout:20000});
  const first=await host('session');assert.equal(Object.keys(first.project.tracks).length,2);
  console.log('Fresh native browser edit checkpoint passed');
  const edited=structuredClone(first.project);edited.tracks['host-midi'].name='Local rename';edited.clips['host-clip'].gain=0.3;
  const divergentId=await page.evaluate(async({project,base})=>{const {sessionCopies}=await import('./SessionCopies.mjs');return sessionCopies.createCopy({project,base,label:'Offline edits'});},{project:edited,base:{session_id:first.session_id,revision:first.revision,plugins:[],project:first.project}});
  const remote=structuredClone(first.project);remote.tracks['host-midi'].name='Desktop rename';remote.tracks['host-midi'].gain=0.6;
  const updated=await host('session-update',{session_id:first.session_id,revision:first.revision,project:remote});assert.equal(updated.revision,2);
  await page.goto('http://127.0.0.1:8770/?host-session='+divergentId);await boot();await pair();
  await page.getByRole('button',{name:'Sync now',exact:true}).click();
  await page.getByRole('heading',{name:'Review changes from both devices'}).waitFor();
  assert.equal(await page.locator('.sync-dialog fieldset').count(),1);
  assert.equal(await page.getByRole('button',{name:'Send combined version'}).isDisabled(),true);
  const racing=structuredClone(remote);racing.tracks['host-midi'].gain=0.8;
  assert.equal((await host('session-update',{session_id:first.session_id,revision:2,project:racing})).revision,3);
  await page.locator('.sync-dialog input[value=local]').check();
  await page.getByRole('button',{name:'Send combined version'}).click();
  await page.getByText('Session changed; refresh history before sending edits. Your local copy is unchanged.',{exact:true}).waitFor();
  assert.equal(new URL(page.url()).searchParams.get('host-session'),divergentId);
  assert.equal((await host('session')).project.tracks['host-midi'].name,'Desktop rename');
  await page.getByRole('button',{name:'Sync now',exact:true}).click();
  await page.getByRole('heading',{name:'Review changes from both devices'}).waitFor();
  await page.locator('.sync-dialog input[value=local]').check();
  await page.getByRole('button',{name:'Send combined version'}).click();
  await page.waitForURL(url=>url.searchParams.get('host-session')!==divergentId);
  const merged=await host('session');assert.equal(merged.revision,4);
  assert.equal(merged.project.tracks['host-midi'].name,'Local rename');assert.equal(merged.project.tracks['host-midi'].gain,0.8);assert.equal(merged.project.clips['host-clip'].gain,0.3);
  const combinedId=new URL(page.url()).searchParams.get('host-session');
  console.log('Piecewise conflict resolution preserved both devices edits');
  await boot();if(!await page.locator('.session-sync').evaluate(node=>node.open))await page.getByText('Session sync',{exact:true}).click();
  const exportPromise=page.waitForEvent('download');await page.getByRole('button',{name:'Export project file'}).click();const exported=await exportPromise;
  const exportPath=path.join(tmp,'exported.wormwood');await exported.saveAs(exportPath);assert.deepEqual(JSON.parse(fs.readFileSync(exportPath)),merged.project);
  await page.getByLabel('Local session copies').selectOption(divergentId);
  const downloadPromise=page.waitForEvent('download');await page.getByRole('button',{name:'Download backup',exact:true}).click();const download=await downloadPromise;
  const backupPath=path.join(tmp,'session.mirror-session.json');await download.saveAs(backupPath);
  const backup=JSON.parse(fs.readFileSync(backupPath));assert.equal(backup.project.tracks['host-midi'].name,'Local rename');assert.equal(backup.project.tracks['host-midi'].gain,0.1);assert(!JSON.stringify(backup).includes(token));
  const countBefore=await page.getByLabel('Local session copies').locator('option').count();
  await page.locator('input[type=file]').setInputFiles(backupPath);
  await page.getByText('Backup imported as a new local copy. Open it when you are ready.',{exact:true}).waitFor();
  assert.equal(await page.getByLabel('Local session copies').locator('option').count(),countBefore+1);
  const originals=await page.evaluate(async({id})=>{const {sessionCopies}=await import('./SessionCopies.mjs');return sessionCopies.readCopy(id);},{id:divergentId});assert.equal(originals.project.tracks['host-midi'].name,'Local rename');
  console.log('Backup import retained the original independent copy');
  const competing=await context.newPage();await competing.goto(page.url());await competing.locator('#start-button').click();await competing.getByText('This project copy is already open in another tab. Close that tab before opening this copy.',{exact:true}).waitFor();await competing.close();
  console.log('Competing tab blocked from overwriting an open project');
  await page.getByLabel('Local session copies').selectOption(combinedId);
  await context.setOffline(true);await addTrack();
  const offlineDownloadPromise=page.waitForEvent('download');await page.getByRole('button',{name:'Download backup',exact:true}).click();const offlineDownload=await offlineDownloadPromise;
  const offlinePath=path.join(tmp,'offline.mirror-session.json');await offlineDownload.saveAs(offlinePath);const offlineBackup=JSON.parse(fs.readFileSync(offlinePath));assert.equal(Object.keys(offlineBackup.project.tracks).length,3);
  await context.setOffline(false);
  console.log('Offline open-tab edit and local backup passed');
  const report={freshCheckpoint:true,conflictChoice:true,concurrentHostUpdateRejected:true,independentEditsPreserved:true,originalCopyPreserved:true,backupRoundTrip:true,nativeProjectExport:true,competingTabBlocked:true,offlineOpenTabEdit:true,desktopAudioRequests:audioRequests,hostRevision:merged.revision};assert.equal(audioRequests,0);
  fs.writeFileSync(path.join(root,'output/session-host/sync-workspace-check.json'),JSON.stringify(report,null,2)+'\n');
  await page.screenshot({path:path.join(root,'output/session-host/sync-workspace.png')});console.log(JSON.stringify(report));
 }catch(error){try{await debugPage?.screenshot({path:path.join(root,'output/session-host/sync-workspace-failure.png')});}catch{}throw error;}
 finally{if(browser)await browser.close();if(native.exitCode===null){native.kill('SIGTERM');await Promise.race([new Promise(resolve=>native.once('exit',resolve)),sleep(3000)]);}if(native.exitCode===null)native.kill('SIGKILL');fs.rmSync(tmp,{recursive:true,force:true});}
})().catch(error=>{console.error(error);process.exitCode=1;});
