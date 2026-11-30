// A disposable no-purchase account verifies actual shared login across origins.
// Recovery words stay only in this process/browser memory and are never logged.
const {chromium}=require('../browser/runtime/node_modules/playwright');
const assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path');
(async()=>{let browser,words='';const root=path.resolve(__dirname,'../..');try{
 browser=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:true});
 const context=await browser.newContext({viewport:{width:1280,height:850}}),site=await context.newPage();
 await site.goto('https://prismals.net/sign-in.html');const account=site.locator('#sign-in-account');
 await account.getByRole('button',{name:'Create an account',exact:true}).click();
 words=await account.locator('.account-phrase').textContent();assert.equal(words.trim().split(/\s+/).length,24);
 await account.getByRole('checkbox',{name:'I saved my recovery phrase privately.'}).check();await account.getByRole('button',{name:'Continue',exact:true}).click();
 await account.locator('.account-status').filter({hasText:/^Signed in ·/}).waitFor({timeout:25000});
 await site.locator('[data-account-link]').filter({hasText:/^My account$/}).waitFor({timeout:15000});
 assert.equal((await account.locator('.account-phrase').textContent()).length,0,'Recovery display must clear');
 const web=await context.newPage();await web.goto('https://mirror.prismals.net/');
 await web.locator('.web-account > summary').filter({hasText:/^Signed in ·/}).waitFor({timeout:25000});
 assert.equal(await web.locator('.web-account').getByRole('button',{name:'Sign in',exact:true}).isVisible(),false);
 await web.locator('.web-account > summary').click();await web.getByRole('button',{name:'Sign out',exact:true}).click();
 await web.locator('.account-status').filter({hasText:'Not signed in'}).waitFor();
 await web.getByText('Sign in with recovery phrase',{exact:true}).click();await web.getByLabel('24-word recovery phrase',{exact:true}).fill(words);
 const before=web.url();await web.getByRole('button',{name:'Sign in',exact:true}).click();
 await web.locator('.web-account > summary').filter({hasText:/^Signed in ·/}).waitFor({timeout:25000});assert.equal(web.url(),before);
 assert.equal((await web.locator('.account-phrase').textContent()).length,0,'Recovery display must clear');assert.equal((await web.locator('textarea').inputValue()).length,0,'Recovery input must clear');
 await site.goto('https://prismals.net/downloads');await site.locator('#status').filter({hasText:/^Signed in ·/}).waitFor();
 assert.equal(await site.getByRole('button',{name:'Create an account',exact:true}).count(),0);
 assert.equal(await site.locator('nav').getByRole('link',{name:'WebDAW',exact:true}).getAttribute('href'),'https://mirror.prismals.net/');
 await web.locator('.web-account > summary').click();await web.getByRole('button',{name:'Sign out',exact:true}).click();
 await web.locator('.account-status').filter({hasText:'Not signed in'}).waitFor();words='';
 const report={websiteSignInRecognizedInWebDaw:true,inlineWebDawSignIn:true,noNavigationOnInlineSignIn:true,webDawSignInRecognizedInDownloads:true,downloadsContainsNoAccountCreation:true,webDawNavigation:true,recoveryFieldsCleared:true,disposableAccountSignedOut:true};
 fs.writeFileSync(path.join(root,'output/session-host/public-account-flow-check.json'),JSON.stringify(report,null,2)+'\n');
 await web.screenshot({path:path.join(root,'output/session-host/web-account-signed-out.png')});console.log(JSON.stringify(report));
 }finally{words='';await browser?.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
