const {chromium}=require('playwright');
(async()=>{
const b=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:true,args:['--enable-unsafe-webgpu']});
const p=await b.newPage({viewport:{width:1280,height:800}});p.on('console',m=>console.log(m.type(),m.text().slice(0,700)));p.on('pageerror',e=>console.log('PAGE',e));p.on('response',r=>{if(r.status()>=400)console.log('HTTP',r.status(),r.url());});
await p.goto('http://127.0.0.1:8770/');await p.locator('button').first().click();
await p.waitForFunction(()=>globalThis.mirrorStatus?.frame?.sprites>20,{},{timeout:120000});await p.waitForTimeout(2000);
console.log('FRAME',await p.evaluate(()=>({frame:mirrorStatus.frame,audio:mirrorAudio.stats})));
await p.screenshot({path:'output/browser-game/edit-before.png'});
await p.mouse.move(145,251);await p.mouse.down();await p.waitForTimeout(250);await p.mouse.move(610,400,{steps:18});await p.waitForTimeout(250);await p.mouse.up();await p.waitForTimeout(3500);
await p.screenshot({path:'output/browser-game/edit-track.png'});
console.log('SAVES',await p.evaluate(async()=>{const{openSaves}=await import('./Storage.mjs');return(await(await openSaves()).load()).map(f=>({path:f.path,text:new TextDecoder().decode(f.bytes).slice(0,500)}));}));
await p.keyboard.press('Escape');await p.waitForTimeout(1000);if(await p.getByRole('button',{name:'Return to game'}).isVisible()){await p.getByRole('button',{name:'Return to game'}).click();await p.waitForTimeout(5000);}
console.log('AFTER',await p.evaluate(()=>({frame:mirrorStatus.frame,audio:mirrorAudio.stats})));
await b.close();})().catch(e=>{console.error(e);process.exitCode=1});
