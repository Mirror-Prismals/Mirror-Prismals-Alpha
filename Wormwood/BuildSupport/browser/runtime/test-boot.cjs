const {chromium}=require('playwright');
(async()=>{
const b=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:true,args:['--enable-unsafe-webgpu']});
const p=await b.newPage({viewport:{width:1000,height:700}});p.on('console',m=>console.log(m.type(),m.text().slice(0,1400)));p.on('pageerror',e=>console.log('PAGE',e));
await p.goto('http://127.0.0.1:8770/?visual-only');await p.locator('button').click();
for(let i=0;i<6;i++){await p.waitForTimeout(5000);console.log('STATUS',await p.locator('#status').innerText());}
await p.screenshot({path:'output/browser-game/first-boot.png'});await b.close();
})().catch(e=>{console.error(e);process.exitCode=1});
