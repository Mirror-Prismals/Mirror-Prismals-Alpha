// Real native project host + CryptoKit process + ciphertext-only Node relay.
const {spawn,execFileSync}=require('node:child_process');const fs=require('node:fs');const path=require('node:path');const assert=require('node:assert/strict');const {pathToFileURL}=require('node:url');
const root=path.resolve(__dirname,'../..');const tmp=fs.mkdtempSync('/private/tmp/mirror-encrypted-relay-');const children=[];
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
function launch(command,args,options={}){const child=spawn(command,args,{cwd:root,env:process.env,stdio:['pipe','pipe','pipe'],...options});children.push(child);return child;}
async function until(get,timeout=15000){const end=Date.now()+timeout;while(Date.now()<end){const value=get();if(value)return value;await sleep(50);}throw Error('Fixture timed out');}
(async()=>{try{
 // Never execute a predictable file from the shared temporary directory.
 // mkdtemp creates this test-owned directory with mode 0700; a fresh helper
 // is built inside it unless the caller explicitly selects a trusted binary.
 const helper=process.env.MIRROR_SYNC_HELPER||path.join(tmp,'mirror-sync-host');
 if(!process.env.MIRROR_SYNC_HELPER){const cache=path.join(tmp,'swift-cache');fs.mkdirSync(cache);require('./build_relay_helper.cjs')(helper,cache);}
 const project=path.join(tmp,'project.wormwood');fs.copyFileSync(path.join(root,'output/session-host/test-session.wormwood'),project);
 const large=process.env.MIRROR_RELAY_LARGE==='1';
 if(large){const document=JSON.parse(fs.readFileSync(project,'utf8'));document.sources['large-audio']={sample_rate:48000,channels:1,samples:Array.from({length:393216},(_,i)=>Math.round(Math.sin(i*0.012)*5000000)/10000000)};fs.writeFileSync(project,JSON.stringify(document));assert(fs.statSync(project).size>3*1024*1024);}
 const relay=launch(process.execPath,[path.join(root,'../sites/prismals-commerce/test/sync-server.mjs')]);let relayLog='';relay.stdout.on('data',b=>relayLog+=b);await until(()=>relayLog.includes('ready'));
 const integrated=process.env.MIRROR_RELAY_INTEGRATED==='1';
 const native=launch(process.env.MIRROR_TEST_ENGINE||path.join(root,'target/release/wormwood'),['--session-sync-host',project,'--seconds',integrated?'180':'240'],{env:{...process.env,WORMWOOD_REMOTE_PORT:'18749',WORMWOOD_OUTPUT_ROOT:tmp,...(integrated?{MIRROR_SYNC_RELAY:'http://127.0.0.1:8791',MIRROR_RELAY_DEVELOPMENT:'1',MIRROR_SYNC_HELPER:helper}:{})}});let nativeLog='';native.stderr.on('data',b=>nativeLog+=b);const local=(await until(()=>nativeLog.match(/http:\/\/127\.0\.0\.1:18749\/#([a-f0-9]{48})/)))[0];
 let link;
 if(integrated){link=(await until(()=>nativeLog.match(/https:\/\/mirror\.prismals\.net\/\?sync-preview=1#[^\s]+/)))[0];}
 else {
  const companion=launch(helper,[],{env:{...process.env,MIRROR_RELAY_DEVELOPMENT:'1'}});companion.stderr.on('data',b=>process.stderr.write(b));let companionLog='';companion.stdout.on('data',b=>companionLog+=b);companion.stdin.end(JSON.stringify({relay:'http://127.0.0.1:8791',local:'http://127.0.0.1:18749',token:local.split('#')[1]})+'\n');
  link=(await until(()=>companionLog.match(/https:\/\/mirror\.prismals\.net\/\?sync-preview=1#[^\s]+/)))[0];
 }
 const {connectRelay,relayCipher,parsePairingLink}=await import(pathToFileURL(path.join(root,'Platform/Browser/SyncRelay.mjs')));
 let ciphertextOnly=true,lostSubmit=false,lostReply=false;const fetcher=async(url,options)=>{if(options.body?.includes('host-midi')||options.body?.includes('Remote encrypted edit'))ciphertextOnly=false;const response=await fetch(url,{...options,headers:{...options.headers,Origin:'http://127.0.0.1:8770',Cookie:'mirror-test=buyer'}});
  if(process.env.MIRROR_RELAY_RETRY==='1'&&response.ok){if(!lostSubmit&&url.endsWith('/requests')&&options.method==='POST'){lostSubmit=true;await response.arrayBuffer();throw Error('Synthetic lost submit acknowledgement');}if(!lostReply&&/\/requests\/[a-f0-9]{32}$/.test(url)&&options.method==='GET'&&response.status===200){lostReply=true;await response.arrayBuffer();throw Error('Synthetic lost completed reply');}}return response;};
 const client=await connectRelay(link,{origin:'http://127.0.0.1:8791',fetcher});
 console.log('Downloading host project');const first=await client.request('session');assert.equal(first.revision,0);
 const edited=structuredClone(first.project);edited.tracks['host-midi'].name='Remote encrypted edit';
 console.log('Uploading edited project');const sent=await client.request('session-update',{session_id:first.session_id,revision:first.revision,project:edited});assert.equal(sent.ok,true);assert.equal(sent.revision,1);
 console.log('Verifying host project');const current=await client.request('session');assert.equal(current.project.tracks['host-midi'].name,'Remote encrypted edit');
 console.log('Checking stale rejection');const stale=await client.request('session-update',{session_id:first.session_id,revision:0,project:edited});assert.equal(stale.ok,false);
 const history=await client.request('history');assert.equal(history.history.length,2);
 console.log('Restoring history');const restored=await client.request('session-update',{session_id:first.session_id,revision:1,restore_revision:0});assert.equal(restored.revision,2);
 assert.deepEqual((await client.request('session')).project,first.project);assert(ciphertextOnly);
 let browserRoundTrip=false;
 if(process.env.MIRROR_RELAY_BROWSER==='1'){
  const {chromium}=require('../browser/runtime/node_modules/playwright');const browser=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:true});
  try{const page=await browser.newPage({viewport:{width:1280,height:800}});let audioRequests=0;page.on('request',request=>{if(request.url().endsWith('/audio'))audioRequests++;});
   await page.route('https://api.prismals.net/api/sync/**',async route=>{const request=route.request();const response=await fetch(request.url().replace('https://api.prismals.net','http://127.0.0.1:8791'),{method:request.method(),headers:{'Content-Type':'application/json',Origin:'http://127.0.0.1:8770',Cookie:'mirror-test=buyer'},body:request.postData()??undefined});await route.fulfill({status:response.status,body:await response.text(),headers:{'Content-Type':'application/json','Access-Control-Allow-Origin':'http://127.0.0.1:8770','Access-Control-Allow-Credentials':'true'}});});
   async function boot(){await page.locator('#start-button').click();await page.waitForFunction(()=>globalThis.mirrorStatus?.frame?.sprites>20,{},{timeout:120000});}
   async function connect(){const panel=page.locator('.session-sync');if(!await panel.evaluate(node=>node.open))await page.getByText('Session sync',{exact:true}).click();await page.getByPlaceholder('Paste local pairing link').fill(link);await page.getByRole('button',{name:'Connect',exact:true}).click();}
   await page.goto('http://127.0.0.1:8770/');await boot();await connect();
   await page.waitForURL(u=>u.searchParams.has('host-session'),{timeout:120000});await boot();
   // The localhost relay fixture reuses the production-origin invite manually.
   await connect();await page.getByRole('button',{name:'Disconnect',exact:true}).waitFor({timeout:30000});
   await page.mouse.move(145,251);await page.mouse.down();await page.waitForTimeout(250);await page.mouse.move(610,420,{steps:18});await page.waitForTimeout(250);await page.mouse.up();await page.waitForTimeout(2500);
   await page.getByRole('button',{name:'Sync now',exact:true}).click();await page.getByText('Host updated to revision 3',{exact:true}).waitFor({timeout:30000});
   assert.equal(Object.keys((await client.request('session')).project.tracks).length,2);assert.equal(audioRequests,0);browserRoundTrip=true;
   await page.screenshot({path:path.join(root,'output/session-host/encrypted-relay-browser.png')});
  }finally{await browser.close();}
 }
 if(process.env.MIRROR_RELAY_RETRY==='1')assert(lostSubmit&&lostReply);
 // Partial, reordered and wrong-digest chunks must never reach ProjectOpen.
 const pairing=parsePairingLink(link),cipher=await relayCipher(pairing.key),relayRoot='http://127.0.0.1:8791/api/sync/hosts/'+pairing.host;
 async function raw(operation,body){const id=require('node:crypto').randomBytes(16).toString('hex'),packet=await cipher.seal(pairing.host,id,'request',{operation,body});await fetcher(relayRoot+'/requests',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({id,packet})});for(let i=0;i<150;i++){const response=await fetcher(relayRoot+'/requests/'+id,{method:'GET',headers:{}}),value=await response.json();if(response.status===200){const reply=await cipher.open(pairing.host,id,'response',value.packet);await fetcher(relayRoot+'/requests/'+id,{method:'DELETE',headers:{}});return reply;}await sleep(100);}throw Error('Raw operation timed out');}
 const transfer='aa'.repeat(16),zeroHash='00'.repeat(32);
 assert.equal((await raw('upload-start',{transfer,size:4,digest:zeroHash})).ok,true);
 assert.equal((await raw('upload-chunk',{transfer,index:1,data:Buffer.from('test').toString('base64')})).ok,false);
 assert.equal((await raw('upload-finish',{transfer})).ok,false);
 assert.equal((await raw('upload-chunk',{transfer,index:0,data:Buffer.from('test').toString('base64')})).ok,true);
 assert.equal((await raw('upload-finish',{transfer})).ok,false);
 assert.equal((await raw('upload-cancel',{transfer})).ok,true);
 assert.equal((await client.request('history')).revision,browserRoundTrip?3:2);
 const report={cryptoKitWebCryptoInterop:true,nativeProjectRoundTrip:true,encryptedBodiesOnly:true,staleRejected:true,restorePassed:true,invalidChunksRejected:true,desktopAudioRequests:0,browserRoundTrip,integratedNativeLauncher:integrated,projectBytes:fs.statSync(project).size,lostSubmitRecovered:lostSubmit,lostReplyRecovered:lostReply};
 fs.writeFileSync(path.join(root,'output/session-host/encrypted-relay-check.json'),JSON.stringify(report,null,2));fs.writeFileSync(path.join(root,'output/session-host/'+(integrated?'encrypted-relay-integrated':browserRoundTrip?'encrypted-relay-browser':'encrypted-relay-protocol')+'.json'),JSON.stringify(report,null,2));console.log(JSON.stringify(report));
}finally{for(const child of children.reverse()){if(child.exitCode===null){child.kill('SIGTERM');await Promise.race([new Promise(r=>child.once('exit',r)),sleep(3000)]);if(child.exitCode===null)child.kill('SIGKILL');}}fs.rmSync(tmp,{recursive:true,force:true});}})().catch(e=>{console.error(e);process.exitCode=1;});
