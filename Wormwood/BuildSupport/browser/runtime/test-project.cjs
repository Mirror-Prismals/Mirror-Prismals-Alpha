const {chromium}=require('playwright');
const assert=require('node:assert/strict');
async function documentIn(page){return page.evaluate(async()=>{const {openSaves}=await import(new URL('./Storage.mjs',document.baseURI));const file=(await(await openSaves()).load()).find(f=>f.path==='USER/Workstation/Current.wormwood');return file?JSON.parse(new TextDecoder().decode(file.bytes)):null;});}
async function boot(page){await page.locator('#start-button').click();await page.waitForFunction(()=>globalThis.mirrorStatus?.frame?.sprites>20,{},{timeout:120000});await page.waitForTimeout(2000);}
(async()=>{
 const target=process.env.MIRROR_TEST_URL||'http://127.0.0.1:8770/';
 const standalone=new URL(target).searchParams.get('mode')!=='game';
 const args=[];if(process.env.MIRROR_TEST_RESOLVE)args.push(`--host-resolver-rules=MAP mirror.prismals.net ${process.env.MIRROR_TEST_RESOLVE}`);
 const browser=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:true,args});
 try{
  const page=await browser.newPage({viewport:{width:1280,height:800}}),errors=[];
  page.on('pageerror',error=>errors.push(String(error)));page.on('console',m=>{if(m.type()==='error')errors.push(m.text());});
  await page.goto(target);await boot(page);
  await page.mouse.move(145,251);await page.mouse.down();await page.waitForTimeout(250);await page.mouse.move(610,400,{steps:18});await page.waitForTimeout(250);await page.mouse.up();await page.waitForTimeout(2500);
  assert.equal(Object.keys((await documentIn(page)).tracks).length,1);
  await page.mouse.move(485,386);await page.mouse.down();await page.waitForTimeout(300);await page.mouse.move(710,386,{steps:16});await page.waitForTimeout(300);await page.mouse.up();await page.waitForTimeout(500);
  await page.keyboard.press('Meta+Shift+KeyM');await page.waitForTimeout(3000);
  let doc=await documentIn(page);console.log('CREATED',JSON.stringify(doc));
  assert.equal(Object.keys(doc.clips).length,1,'Range shortcut creates a MIDI clip');
  await page.mouse.click(550,386);await page.waitForTimeout(90);await page.mouse.click(550,386);await page.waitForTimeout(2000);
  console.log('EDITOR_TITLE',await page.title());
  assert.match(await page.title(),/Piano roll/);
  await page.screenshot({path:'output/browser-game/piano-running.png'});
  // The note editor consumes clicks through the same game input path.
  await page.mouse.click(600,410);await page.waitForTimeout(2500);
  doc=await documentIn(page);console.log('AFTER_NOTE',JSON.stringify(doc.clips));
  assert.equal(Object.values(doc.clips)[0].content.Midi.notes.length,1,'Piano roll click saves a real note');
  await page.screenshot({path:'output/browser-game/piano-with-note.png'});
  console.log('AUDIO',await page.evaluate(()=>mirrorAudio.stats));
  if(process.env.MIRROR_TEST_RESTORE_URL)await page.goto(process.env.MIRROR_TEST_RESTORE_URL);else await page.reload();await boot(page);
  const restored=await documentIn(page);assert.deepEqual(restored.tracks,doc.tracks);assert.deepEqual(restored.clips,doc.clips);
  await page.screenshot({path:'output/browser-game/project-restored.png'});
  console.log('RESTORED',Object.keys(restored.tracks).length,Object.keys(restored.clips).length);
  await page.keyboard.press('Escape');await page.waitForTimeout(1000);
  const restoredStandalone=new URL(process.env.MIRROR_TEST_RESTORE_URL||target).searchParams.get('mode')!=='game';
  if(restoredStandalone){
   assert.equal(await page.getByRole('button',{name:'Return to game'}).count(),0,'DAW-only pause menu must not promise an unavailable game transition');
   await page.getByRole('button',{name:/^(BACK TO WORKSTATION|Resume)$/i}).click();await page.waitForFunction(()=>!document.querySelector('[aria-label="Mirror pause menu"]:not([hidden]),.pause-menu:not([hidden])'),{},{timeout:30000});assert.equal(await page.evaluate(()=>mirrorStatus.frame.workstation),true);
  }else{await page.getByRole('button',{name:'Return to game'}).click();await page.waitForFunction(()=>mirrorStatus.frame.workstation===false,{},{timeout:30000});}
  await page.screenshot({path:'output/browser-game/game-running.png'});
  if(process.env.MIRROR_TEST_PUBLIC==='1'){assert.equal(await page.getByText('Session sync',{exact:true}).count(),0);assert.equal((await page.request.get(new URL('/host-bridge/session',target).href)).status(),404);assert.equal(await page.evaluate(()=>crossOriginIsolated),true);}
  assert.deepEqual(errors,[]);console.log('PROJECT_TEST_PASS',standalone?'daw-only':'game',restoredStandalone?'restored in daw-only':'restored in game');
 }finally{await browser.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
