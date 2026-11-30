// Exercise the real browser engine and durable project store with a disposable
// foreground host fixture. Run after BuildSupport/browser/build.sh.
const assert=require('node:assert/strict');
const {spawn}=require('node:child_process');
const fs=require('node:fs');
const path=require('node:path');
const {chromium}=require('../browser/runtime/node_modules/playwright');

const root=path.resolve(__dirname,'../..');
const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms));
const port=process.env.MIRROR_FOLLOW_TEST_PORT||'8772';
const address=`http://127.0.0.1:${port}`;
const track='host-midi';

async function check(){
 const project=JSON.parse(fs.readFileSync(path.join(root,'output/session-host/test-session.wormwood'),'utf8'));
 assert(project.tracks[track]);
 let remote={session_id:'1'.repeat(64),revision:0,project};
 let uploads=0,remoteAudioRequests=0,historyRequests=0,downloadCount=0;
 const errors=[];
 const updateDesktop=name=>{
  remote=structuredClone(remote);remote.revision++;remote.project.tracks[track].name=name;
 };
 const server=spawn('python3',[path.join(root,'BuildSupport/browser/serve.py')],{
  cwd:root,env:{...process.env,MIRROR_BROWSER_PORT:port},stdio:['ignore','ignore','pipe'],
 });
 let serverError='',browser;
 server.stderr.on('data',data=>{serverError=(serverError+data).slice(-2000);});
 try{
  for(let retry=0;retry<50;retry++){
   if(server.exitCode!==null)throw Error('Browser server failed. '+serverError);
   if(await fetch(address).then(result=>result.ok).catch(()=>false))break;
   await wait(100);
  }
  browser=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:true});
  const context=await browser.newContext({viewport:{width:1280,height:800},serviceWorkers:'block'});
  await context.route(`${address}/host-bridge/**`,route=>{
   let body;
   switch(new URL(route.request().url()).pathname){
   case '/host-bridge/status':body={available:true};break;
   case '/host-bridge/history':historyRequests++;body={session_id:remote.session_id,revision:remote.revision,live_editing:true,history:[]};break;
   case '/host-bridge/session':downloadCount++;body=remote;break;
   case '/host-bridge/session-update':uploads++;body={ok:false,error:'Unexpected upload'};break;
   default:remoteAudioRequests++;return route.fulfill({status:404});
   }
   return route.fulfill({json:body});
  });
  const page=await context.newPage();
  page.setDefaultTimeout(15000);
  page.on('pageerror',error=>errors.push(error.message));
  const connect=page.getByRole('button',{name:'Connect',exact:true});
  await page.goto(`${address}/?local-preview=1&audio-diagnostics=1#local-host=${'2'.repeat(48)}`);
  await connect.click();
  await page.waitForURL(url=>url.searchParams.has('host-session'));
  await page.getByRole('button',{name:'Disconnect',exact:true}).waitFor();
  assert(await page.getByRole('checkbox',{name:'Auto-sync edits'}).isChecked());
  await page.getByRole('button',{name:'Start Mirror',exact:true}).click();
  await page.waitForFunction(()=>globalThis.mirrorStatus?.frame?.drawn,{},{timeout:90000});

  const url=page.url();
  let navigations=0;
  page.on('framenavigated',frame=>{if(frame===page.mainFrame())navigations++;});
  const readCopy=()=>page.evaluate(async()=>{
   const {sessionCopies}=await import('/SessionCopies.mjs');
   return sessionCopies.readCopy(new URL(location).searchParams.get('host-session'));
  });
  async function setPlaying(expected){
   for(let attempt=0;attempt<3;attempt++){
    if(await page.evaluate(value=>mirrorAudio.stats.transport?.playing===value,expected))return;
    await page.locator('#game').focus();await page.mouse.move(500,380);
    await page.keyboard.down('Space');await wait(300);await page.keyboard.up('Space');
    try{await page.waitForFunction(value=>mirrorAudio.stats.transport?.playing===value,expected,{timeout:2500});return;}catch{}
   }
   throw Error('Browser transport did not '+(expected?'start':'pause'));
  }
  await setPlaying(true);
  const before=await readCopy();updateDesktop('Desktop updated during playback');
  await page.getByText(/Waiting for a pause in playback or editing/).waitFor({timeout:40000});
  assert.equal((await readCopy()).base.revision,before.base.revision);
  assert(await page.evaluate(()=>mirrorAudio.stats.transport.playing));
  await setPlaying(false);
  await page.getByText('Desktop changes synced here.',{exact:true}).waitFor({timeout:40000});
  let followed=await readCopy();
  assert.equal(followed.base.revision,remote.revision);
  assert.equal(followed.project.tracks[track].name,remote.project.tracks[track].name);
  assert.equal(followed.base.project.tracks[track].name,remote.project.tracks[track].name);
  assert.equal(navigations,0);assert.equal(page.url(),url);
  console.log('Browser project followed the desktop after playback paused, using the same tab and local copy.');
  await page.getByText('Your saved edits are synced.',{exact:true}).waitFor({timeout:40000});
  assert.equal(uploads,0,'An incoming change must not be echoed to the host.');

  updateDesktop('Desktop edit applied with Sync now');
  await page.getByRole('button',{name:'Sync now',exact:true}).click();
  await page.waitForFunction(()=>document.querySelector('.sync-status').textContent==='Desktop changes synced here.');
  followed=await readCopy();
  assert.equal(followed.base.revision,remote.revision);
  assert.equal(followed.project.tracks[track].name,remote.project.tracks[track].name);
  assert.equal(navigations,0);assert.equal(page.url(),url);

  // The project getter returns a separate snapshot. Make the local edit via
  // the actual canvas so the running engine also has unsynced changes.
  updateDesktop('Desktop edit while browser works');
  await page.mouse.move(145,251);await page.mouse.down();await wait(200);
  await page.mouse.move(610,420,{steps:18});await wait(200);await page.mouse.up();
  await page.waitForFunction(async initial=>{
   const {sessionCopies}=await import('/SessionCopies.mjs');
   const copy=await sessionCopies.readCopy(new URL(location).searchParams.get('host-session'));
   return Object.keys(copy.project.tracks).length>initial;
  },Object.keys(followed.project.tracks).length);
  await page.getByRole('button',{name:'Review changes',exact:true}).waitFor({timeout:40000});
  const conflicted=await readCopy();
  assert.equal(conflicted.base.revision,followed.base.revision);
  assert.equal(conflicted.project.tracks[track].name,followed.project.tracks[track].name);
  assert.notEqual(remote.project.tracks[track].name,conflicted.project.tracks[track].name);
  assert.equal(Object.keys(conflicted.project.tracks).length,Object.keys(followed.project.tracks).length+1);
  assert.equal(navigations,0);assert.equal(await page.locator('dialog[open]').count(),0);
  assert.deepEqual(errors,[]);assert.equal(uploads,0);assert.equal(remoteAudioRequests,0);
  console.log(JSON.stringify({followedAfterPlayback:true,manualSyncAppliedInPlace:true,preservedBothOnConflict:true,noIdleEcho:true,navigations,uploads,remoteAudioRequests,historyRequests,downloadCount}));
 }finally{
  await browser?.close();
  if(server.exitCode===null){server.kill();await Promise.race([new Promise(resolve=>server.once('exit',resolve)),wait(2000)]);}
 }
}

check().catch(error=>{console.error(error);process.exitCode=1;});
