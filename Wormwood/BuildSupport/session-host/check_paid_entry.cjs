// Exercises the real Main bootstrap without loading audio/game WASM.
const {chromium}=require('../browser/runtime/node_modules/playwright');const fs=require('node:fs'),path=require('node:path'),assert=require('node:assert/strict');
(async()=>{const root=path.resolve(__dirname,'../..'),source=path.join(root,'Platform/Browser');let browser;try{
 browser=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:true});
 for(const status of [401,403]){
  const context=await browser.newContext(),page=await context.newPage();let wasm=0;
  await context.route('https://api.prismals.net/**',route=>{const endpoint=new URL(route.request().url()).pathname;return route.fulfill({status:endpoint==='/web-access/ticket'?status:200,contentType:'application/json',headers:{'Access-Control-Allow-Origin':'https://mirror.prismals.test','Access-Control-Allow-Credentials':'true'},body:JSON.stringify(endpoint==='/me'?{account:null}:{error:'test'})});});
  await context.route('https://mirror.prismals.test/**',route=>{const p=new URL(route.request().url()).pathname;if(p.endsWith('.wasm'))wasm++;
   if(p==='/'){let html=fs.readFileSync(path.join(source,'index.html'),'utf8').replace('<html lang="en">','<html lang="en" data-paid-access="required">').replace('<a href="https://prismals.net">','<a id="purchase-link" hidden href="https://prismals.net/store.html">Get Mirror</a><a href="https://prismals.net">');return route.fulfill({contentType:'text/html',body:html});}
   const file=path.resolve(source,'.'+p);if(!file.startsWith(source+path.sep)||!fs.existsSync(file))return route.fulfill({status:404,body:''});return route.fulfill({contentType:p.endsWith('.mjs')?'text/javascript':'text/css',body:fs.readFileSync(file)});
  });
  await page.goto('https://mirror.prismals.test/');await page.getByRole('button',{name:'Start Mirror',exact:true}).click();
  await page.locator('#status').filter({hasText:status===401?'Sign in to your Mirror account':'Mirror ownership is required'}).waitFor();assert.equal(wasm,0);
  if(status===401)assert.equal(await page.locator('.web-account').getAttribute('open'),'');else assert.equal(await page.locator('#purchase-link').isVisible(),true);
  await context.close();
 }
 console.log(JSON.stringify({realBootstrap:true,signedOutStopsBeforeWasm:true,nonOwnerStopsBeforeWasm:true,inlineSignInOpened:true,purchaseLinkShown:true}));
}finally{await browser?.close();}})().catch(error=>{console.error(error.message);process.exitCode=1;});
