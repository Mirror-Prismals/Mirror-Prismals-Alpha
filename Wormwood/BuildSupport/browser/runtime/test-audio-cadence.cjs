const {chromium}=require('playwright');
(async()=>{
 const browser=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:true,args:['--enable-unsafe-webgpu']});
 try{
  const page=await browser.newPage({viewport:{width:1280,height:800}});
  await page.goto('http://127.0.0.1:8770/');await page.locator('#start button').click();
  await page.waitForFunction(()=>mirrorStatus.frame?.sprites>20,{},{timeout:120000});await page.waitForTimeout(2000);
  const read=()=>page.evaluate(()=>({time:performance.now(),frames:mirrorAudio.stats.frames,rate:mirrorAudio.context.sampleRate,underrun:Atomics.load(new Int32Array(mirrorAudio.shared,0,4),2),draws:mirrorStatus.draws}));
  const start=await read();await page.waitForTimeout(15000);const end=await read();
  console.log(JSON.stringify({start,end,productionRatio:(end.frames-start.frames)/((end.time-start.time)/1000*end.rate),underrunSeconds:(end.underrun-start.underrun)/end.rate}));
 }finally{await browser.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
