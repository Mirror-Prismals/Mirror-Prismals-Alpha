const {chromium}=require('playwright');
(async()=>{
const b=await chromium.launch({executablePath:'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',headless:true,args:['--enable-unsafe-webgpu']});
const p=await b.newPage();p.on('console',m=>console.log(m.type(),m.text().slice(0,1200)));p.on('pageerror',console.log);
await p.goto('http://127.0.0.1:8770/');
console.log(await p.evaluate(async()=>{
 const {default:initialize}=await import('./chuck.mjs');const c=await initialize();
 const alloc=s=>{let p=c._malloc(c.lengthBytesUTF8(s)+1);c.stringToUTF8(s,p,c.lengthBytesUTF8(s)+1);return p;};
 const error=c._malloc(512),vm=c._mirror_chuck_open(48000,error,512);
 if(!vm)return {error:c.UTF8ToString(error)};
 c.FS.writeFile('/test.ck','SinOsc s => dac.chan(0); 440 => s.freq; 0.1 => s.gain; 1::second => now;');
 const shred=c._mirror_chuck_compile(vm,alloc('/test.ck'),alloc(''),error,512);
 const buffer=c._malloc(128*18*4);let peak=0;
 for(let i=0;i<20;i++){c._mirror_chuck_run(vm,buffer,128);for(let f=0;f<128;f++)peak=Math.max(peak,Math.abs(c.HEAPF32[buffer/4+f*18]));}
 const result={vm,shred:String(shred),peak,error:c.UTF8ToString(error)};c._mirror_chuck_close(vm);return result;
}));await b.close();})().catch(e=>{console.error(e);process.exitCode=1});
