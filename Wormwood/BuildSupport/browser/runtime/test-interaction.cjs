const {chromium}=require('playwright');
(async()=>{
const b=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:true,args:['--enable-unsafe-webgpu']});
const p=await b.newPage({viewport:{width:1280,height:800}});p.on('console',m=>console.log(m.type(),m.text().slice(0,1000)));p.on('pageerror',e=>console.log('PAGE',e));p.on('response',r=>{if(r.status()>=400)console.log('HTTP',r.status(),r.url());});
await p.goto('http://127.0.0.1:8770/');await p.locator('button').click();
await p.waitForFunction(()=>globalThis.mirrorStatus?.frame?.sprites>20,{},{timeout:120000});
await p.waitForTimeout(5000);console.log('READY',await p.evaluate(()=>globalThis.mirrorStatus));
await p.screenshot({path:'output/browser-game/daw-running.png'});
await p.keyboard.press('ArrowLeft');await p.waitForTimeout(1000);await p.screenshot({path:'output/browser-game/panel-input.png'});
await p.keyboard.press('ArrowLeft');await p.waitForTimeout(1000);
await p.keyboard.press('Escape');await p.waitForTimeout(1000);
console.log('BUTTONS',await p.locator('button:visible').allTextContents());
await p.screenshot({path:'output/browser-game/pause-menu.png'});
const back=p.getByRole('button',{name:'Return to game'});if(await back.isVisible()){await back.click();await p.waitForTimeout(8000);await p.screenshot({path:'output/browser-game/returned-to-game.png'});}
console.log('END',await p.evaluate(()=>globalThis.mirrorStatus));await b.close();
})().catch(e=>{console.error(e);process.exitCode=1});
