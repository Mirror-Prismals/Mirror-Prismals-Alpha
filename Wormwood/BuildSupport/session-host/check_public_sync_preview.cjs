// Public smoke test in a fresh browser context, without customer credentials.
const {chromium}=require('../browser/runtime/node_modules/playwright');
const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
(async()=>{
 const root=path.resolve(__dirname,'../..'),manifest=JSON.parse(fs.readFileSync(path.resolve(root,process.env.MIRROR_WEB_MANIFEST||'output/session-host/sync-workspace-web-manifest.json')));
 const reportName=process.env.MIRROR_WEB_REPORT||'public-sync-workspace';if(!/^[a-z0-9-]+$/.test(reportName))throw Error('Invalid report name');
 const response=await fetch('https://mirror.prismals.net/?sync-preview=1');assert(response.ok);const html=await response.text();assert(html.includes('/releases/'+manifest.preview_release+'/'));
 assert.equal(response.headers.get('cross-origin-opener-policy'),'same-origin');assert.equal(response.headers.get('cross-origin-embedder-policy'),'require-corp');
 const normal=await(await fetch('https://mirror.prismals.net/')).text();const rootUsesRelease=normal.includes('/releases/'+manifest.preview_release+'/');assert.equal(rootUsesRelease,!!process.env.MIRROR_ROOT_UPDATED);
 const health=await(await fetch('https://api.prismals.net/health')).json();assert.equal(health.status,'ok');assert.equal(health.testMode,true);
 let browser;try{
  browser=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:true});const page=await browser.newPage({viewport:{width:1280,height:800}}),errors=[];page.on('pageerror',error=>errors.push(error.message));
  await page.goto('https://mirror.prismals.net/?sync-preview=1');await page.locator('#start-button').click();await page.waitForFunction(()=>globalThis.mirrorStatus?.frame?.sprites>20,{},{timeout:180000});await page.waitForTimeout(1500);
  await page.getByText('Session sync',{exact:true}).click();await page.getByRole('button',{name:'Export project file'}).waitFor();
  assert.equal(errors.length,0,errors.join('\n'));assert(await page.evaluate(()=>crossOriginIsolated));
  if(process.env.MIRROR_CHECK_BACKGROUND)await page.getByRole('checkbox',{name:'Auto-sync edits'}).waitFor();
  await page.screenshot({path:path.join(root,'output/session-host/'+reportName+'.png')});
  const report={release:manifest.preview_release,publicWebGpuBoot:true,copyControlsPresent:true,backgroundControlPresent:!!process.env.MIRROR_CHECK_BACKGROUND,crossOriginIsolated:true,publicRootUnchanged:!rootUsesRelease,publicRootUsesRelease:rootUsesRelease,commerceHealth:true,uncaughtBrowserErrors:errors.length};
  fs.writeFileSync(path.join(root,'output/session-host/'+reportName+'-check.json'),JSON.stringify(report,null,2)+'\n');console.log(JSON.stringify(report));
 }finally{await browser?.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
