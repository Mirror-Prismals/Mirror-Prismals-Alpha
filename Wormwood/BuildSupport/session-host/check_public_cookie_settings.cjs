// Disposable account only. Tokens and recovery words remain in process memory.
const {chromium}=require('../browser/runtime/node_modules/playwright');
const assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path');
(async()=>{let browser,words='';try{
 browser=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:true});
 const context=await browser.newContext(),site=await context.newPage();
 await site.goto('https://prismals.net/my-account.html');const ui=site.locator('#sign-in-account'),option=ui.getByRole('checkbox',{name:'Remember me on this browser',exact:true});
 await ui.getByText('Not signed in',{exact:true}).waitFor();assert.equal(await option.isChecked(),false);assert.equal(await ui.getByRole('checkbox',{name:/Necessary sign-in/}).isDisabled(),true);
 await ui.getByRole('button',{name:'Create an account',exact:true}).click();words=await ui.locator('.account-phrase').textContent();assert.equal(words.split(' ').length,24);
 await ui.getByRole('checkbox',{name:'I saved my recovery phrase privately.'}).check();await ui.getByRole('button',{name:'Continue',exact:true}).click();await ui.getByText(/^Signed in ·/).waitFor();words='';
 let jar=await context.cookies('https://api.prismals.net');let short=jar.find(c=>c.name==='__Host-mirror');assert(short?.httpOnly&&short.secure&&short.sameSite==='Strict');assert.equal(short.expires,-1);assert(!jar.some(c=>c.name==='__Host-mirror-remember'));
 await site.locator('[data-account-link]').filter({hasText:'My account'}).waitFor();
 const save=site.waitForResponse(r=>r.url().endsWith('/account/preferences'));await option.check();assert.equal((await save).status(),200);
 jar=await context.cookies('https://api.prismals.net');const remembered=jar.filter(c=>c.name==='__Host-mirror-remember');assert.equal(remembered.length,1);assert(remembered[0].expires>Date.now()/1000+29*86400&&remembered[0].httpOnly&&remembered[0].secure);
 const restored=await browser.newContext();await restored.addCookies(remembered);const web=await restored.newPage();await web.goto('https://mirror.prismals.net/');await web.locator('.web-account > summary').filter({hasText:/^Signed in ·/}).waitFor({timeout:30000});await web.locator('.web-account > summary').click();const webOption=web.getByRole('checkbox',{name:'Remember me on this browser',exact:true});assert.equal(await webOption.isChecked(),true);
 const disable=web.waitForResponse(r=>r.url().endsWith('/account/preferences'));await webOption.uncheck();assert.equal((await disable).status(),200);assert(!(await restored.cookies('https://api.prismals.net')).some(c=>c.name==='__Host-mirror-remember'));await web.locator('.account-status').filter({hasText:/^Signed in ·/}).waitFor();
 await site.reload();await ui.getByText('Not signed in',{exact:true}).waitFor();await site.screenshot({path:path.resolve(__dirname,'../../output/session-host/my-account-cookie-settings.png'),fullPage:true});
 await web.getByRole('button',{name:'Sign out',exact:true}).click();await web.getByText('Not signed in',{exact:true}).waitFor();assert(!(await restored.cookies('https://api.prismals.net')).some(c=>c.name.startsWith('__Host-mirror')));
 const report={myAccountPage:true,necessaryCookieListedAndLocked:true,rememberOffByDefault:true,sessionCookieHasNoPersistentExpiry:true,persistentCookieSecureAndHttpOnly:true,rememberedLoginSharedWithWebDaw:true,disableRevokesRememberedToken:true,currentSessionContinuesAfterDisable:true,logoutClearsCookies:true};
 fs.writeFileSync(path.resolve(__dirname,'../../output/session-host/public-cookie-settings-check.json'),JSON.stringify(report,null,2)+'\n');console.log(JSON.stringify(report));
}finally{words='';await browser?.close();}})().catch(error=>{console.error(error.message);process.exitCode=1;});
