// Exercises the real HTTP loopback listener and CORS from a disposable Chrome
// profile. The Web DAW page and account API are test fixtures.
const assert=require('node:assert/strict');
const {spawn}=require('node:child_process');
const fs=require('node:fs');
const os=require('node:os');
const path=require('node:path');
const {chromium}=require('../browser/runtime/node_modules/playwright');

const root=path.resolve(__dirname,'../..');
const origin='https://mirror.prismals.net';
const local='http://127.0.0.1:18749';
const fixtureRoot=path.join(root,'output/session-host/third-party-smoke');
const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms));

async function run(){
 const folder=fs.mkdtempSync(path.join(os.tmpdir(),'mirror-local-web-daw-'));
 const project=path.join(folder,'project.wormwood');
 fs.copyFileSync(path.join(fixtureRoot,'SyndtSphere.wormwood'),project);
 const env={...process.env,WORMWOOD_ASSET_ROOT:root,WORMWOOD_OUTPUT_ROOT:folder,
  WORMWOOD_USER_ROOT:path.join(fixtureRoot,'user'),WORMWOOD_REMOTE_PORT:'18749'};
 delete env.WORMWOOD_PLUGIN_BRIDGE;
 delete env.MIRROR_SYNC_RELAY;
 const host=spawn('/bin/zsh',['-c','ulimit -s 65520; exec "$@"','mirror-loopback-check',
  path.resolve(process.argv[2]||path.join(root,'target/release/wormwood')), '--session-host-screen',project,'--seconds','90'],
 {cwd:root,env,stdio:['ignore','pipe','pipe']});
 let logs='',browser,secret='';
 host.stdout.on('data',data=>{logs+=data;});
 host.stderr.on('data',data=>{logs+=data;});
 try{
  for(let attempt=0;attempt<150&&!secret;attempt++){
   if(host.exitCode!==null)throw Error('Sleep Host exited before creating a pairing link.');
   secret=logs.match(/http:\/\/127\.0\.0\.1:18749\/#([a-f0-9]{48})/)?.[1]??'';
   if(!secret)await wait(100);
  }
  assert(secret,'Sleep Host did not open the loopback port.');
  browser=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:true});
  const context=await browser.newContext();
  const cdp=await browser.newBrowserCDPSession();
  const {browserContextIds:[browserContextId]}=await cdp.send('Target.getBrowserContexts');
  let permission;
  for(const candidate of ['loopbackNetwork','localNetworkAccess']){
   try{
    await cdp.send('Browser.grantPermissions',{origin,browserContextId,permissions:[candidate]});
    permission=candidate;
    break;
   }catch{}
  }
  assert(permission,'Installed Chrome does not expose a loopback permission for testing.');
  const page=await context.newPage();
  page.setDefaultTimeout(12000);
  const localhostCalls=[];
  page.on('response',response=>{
   if(response.url().startsWith(local+'/'))localhostCalls.push([new URL(response.url()).pathname,response.status()]);
  });
  await page.route(origin+'/**',async route=>{
   const pathname=new URL(route.request().url()).pathname;
   if(pathname==='/')return route.fulfill({contentType:'text/html',headers:{
    'Content-Security-Policy':"default-src 'none'; script-src 'self'; connect-src 'self' https://api.prismals.net "+local,
   },body:'<!doctype html><title>Same Mac Web DAW test</title><script type="module" src="/test.mjs"></script>'});
   if(pathname==='/test.mjs')return route.fulfill({contentType:'text/javascript',body:
    "import {installHostConnection} from './HostConnection.mjs'; globalThis.testHost=installHostConnection();"});
   if(/^\/[a-zA-Z]+\.mjs$/.test(pathname)){
    const source=path.join(root,'Platform/Browser',pathname.slice(1));
    if(fs.existsSync(source))return route.fulfill({contentType:'text/javascript',path:source});
   }
   return route.fulfill({status:404});
  });
  let account=null,relayRequests=0;
  await page.route('https://api.prismals.net/**',route=>{
   const pathname=new URL(route.request().url()).pathname;
   if(pathname.startsWith('/api/sync/'))relayRequests++;
   if(pathname==='/logout')account=null;
   return route.fulfill({contentType:'application/json',headers:{
    'Access-Control-Allow-Origin':origin,'Access-Control-Allow-Credentials':'true',
   },body:JSON.stringify(pathname==='/me'?{account}:pathname==='/logout'?{ok:true}:{products:[]})});
  });

  const relayFragment='host='+'1'.repeat(32)+'&claim='+'2'.repeat(64)+'&key='+'3'.repeat(64);
  await page.goto(origin+'/?relay-test=1#'+relayFragment);
  await page.getByRole('button',{name:'Connect',exact:true}).click();
  await page.getByText('Sign in to your Mirror account, then click Connect again.',{exact:true}).waitFor();
  assert.equal(relayRequests,0,'An unsigned browser must not try to claim an internet relay host.');

  await page.goto(origin+'/#local-host='+secret);
  let openedDocuments=0;
  const countOpen=()=>{openedDocuments++;};
  page.on('domcontentloaded',countOpen);
  await page.getByRole('button',{name:'Connect',exact:true}).click();
  try{
   await page.waitForURL(url=>url.searchParams.has('host-session'));
   await page.waitForFunction(()=>globalThis.testHost?.usesDirectHost());
  }
  catch{throw Error('Chrome could not reach Sleep Host using '+permission+'. '+await page.locator('.sync-status').textContent());}
  page.off('domcontentloaded',countOpen);
  assert.equal(openedDocuments,1,'Connect should load the host project once');
  const copyId=new URL(page.url()).searchParams.get('host-session');
  assert.equal(new URL(page.url()).hash,'','Pairing should clear the address fragment');
  assert.equal(await page.getByRole('button',{name:'Open host session copy',exact:true}).count(),0);
  const pulls=()=>localhostCalls.filter(([url,status])=>url==='/session'&&status===200).length;
  assert.equal(pulls(),1,'The first connection should pull exactly one snapshot');
  await page.getByRole('checkbox',{name:'Enable desktop plug-ins',exact:true}).check();
  await page.getByText('Ready. Plug-ins are running on this Mac.',{exact:true}).waitFor();
  account='0x'+'a'.repeat(40);
  await page.locator('.web-account > summary').click();
  await page.getByRole('button',{name:'Refresh account',exact:true}).click();
  await page.waitForFunction(()=>document.querySelector('.web-account > summary').textContent.startsWith('Signed in'));
  // The sign-in refresh closes the account panel.
  if(await page.locator('.web-account').getAttribute('open')===null)await page.locator('.web-account > summary').click();
  await page.getByRole('button',{name:'Sign out',exact:true}).click();
  await page.getByText('Not signed in',{exact:true}).waitFor();
  assert(await page.evaluate(()=>testHost.usesDirectHost()),'Signing out must leave the direct host active.');
  const result=await page.evaluate(async()=>{
   const held=Array(128).fill(0);held[60]=0.6;
   const reply=await testHost.processPlugin({track:'midi',sample_rate:48000,start_frame:0,
    clock:[120,0,4,4],held,audio:Array.from({length:1024},()=>[0,0]),sequence:{generation:1,frame:0}});
   return {ok:reply.ok,error:reply.error,frames:reply.audio?.length||0,
    peak:reply.audio?.reduce((max,[left,right])=>Math.max(max,Math.abs(left),Math.abs(right)),0)||0};
  });
  assert(result.ok&&result.frames===1024&&result.peak>0.0001,JSON.stringify(result));
  assert(localhostCalls.some(([url,status])=>url==='/plugin-process'&&status===200),'Desktop PCM must use the actual HTTP loopback socket');

  // Emulate an edit saved by the DAW while disconnected. Neither reconnecting
  // here nor opening the desktop's link again may replace the edited copy.
  await page.getByRole('button',{name:'Disconnect',exact:true}).click();
  assert(!(await page.evaluate(()=>testHost.usesDirectHost())));
  const editedTrack=await page.evaluate(async()=>{
   const {openSaves,sessionStoreName}=await import('/Storage.mjs');
   const {PROJECT_PATH}=await import('/SessionCopies.mjs');
   const store=await openSaves(sessionStoreName());
   try{
    const project=JSON.parse(new TextDecoder().decode(await store.read(PROJECT_PATH)));
    const track=Object.keys(project.tracks)[0];
    project.tracks[track].name='Browser edit made while disconnected';
    await store.write([{path:PROJECT_PATH,bytes:new TextEncoder().encode(JSON.stringify(project))}]);
    return track;
   }finally{store.close();}
  });
  const openedURL=page.url();
  await page.getByLabel('Desktop pairing link',{exact:true}).fill(local+'/#'+secret);
  await page.getByRole('button',{name:'Connect',exact:true}).click();
  await page.getByRole('button',{name:'Disconnect',exact:true}).waitFor();
  assert(await page.evaluate(()=>testHost.usesDirectHost()));
  assert.equal(page.url(),openedURL,'Connecting an already-open matching copy should keep it open');

  await page.goto(origin+'/#local-host='+secret);
  await page.getByRole('button',{name:'Connect',exact:true}).click();
  await page.waitForURL(url=>url.searchParams.get('host-session')===copyId);
  await page.getByRole('button',{name:'Disconnect',exact:true}).waitFor();
  assert(await page.evaluate(()=>testHost.usesDirectHost()));
  assert.equal(pulls(),1,'Re-entering from the desktop link should reuse the existing copy');

  await page.getByRole('button',{name:'Disconnect',exact:true}).click();
  assert(!(await page.evaluate(()=>testHost.usesDirectHost())));
  await context.setOffline(true);
  const exporting=page.waitForEvent('download');
  await page.getByRole('button',{name:'Export project file',exact:true}).click();
  const download=await exporting;
  assert.equal(download.suggestedFilename(),'Mirror-project.wormwood');
  const exported=JSON.parse(fs.readFileSync(await download.path(),'utf8'));
  assert.equal(exported.tracks[editedTrack].name,'Browser edit made while disconnected');
  console.log(JSON.stringify({unsignedLocalPairing:true,relaySignInRequired:true,signOutKeptDirectHost:true,openedWithConnect:true,reopenedSameCopy:true,offlineEditsPreserved:true,offlineExport:true,sleepHostScreen:true,permission,localhostCalls,...result}));
 }catch(error){throw Error(String(error.message).replaceAll(secret||'\0','[pairing secret]'));}
 finally{
  await browser?.close();
  if(host.exitCode===null){host.kill('SIGTERM');await Promise.race([new Promise(resolve=>host.once('exit',resolve)),wait(2000)]);}
  fs.rmSync(folder,{recursive:true,force:true});
 }
}

run().catch(error=>{console.error(error.message);process.exitCode=1;});
