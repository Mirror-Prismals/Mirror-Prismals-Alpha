const test=require('node:test'),assert=require('node:assert/strict'),path=require('node:path');
const fs=require('node:fs'),vm=require('node:vm');
const {parseOptions,pairingToken,assertTransportHealthy}=require('../check_remote_plugins_browser.cjs');
const {instrumentWorklet,summarizeTrials}=require('../KeyToAudioPlayback.cjs');
test('default stock test remains available and custom fixtures stay explicit',()=>{const defaults=parseOptions([]);assert.equal(defaults.port,8771);assert.equal(defaults.hostPort,18769);assert(defaults.project.endsWith('remote-plugin-fixture.wormwood'));const selected=parseOptions(['--project','custom.wormwood','--plugin-root','selected-user','--port','8773','--host-port','18779','--report','vendor-test.json']);assert.equal(selected.project,path.resolve('custom.wormwood'));assert.equal(selected.pluginRoot,path.resolve('selected-user'));assert.equal(selected.port,8773);assert.equal(selected.hostPort,18779);});
test('invalid ports, report paths and unknown options are refused',()=>{for(const args of [['--port','0'],['--host-port','65536'],['--port','NaN'],['--report','../bad.json'],['--unknown','x'],['--project']])assert.throws(()=>parseOptions(args));});
test('pairing extraction requires exact local port and complete token',()=>{const token='a'.repeat(48);assert.equal(pairingToken('prefix http://127.0.0.1:18779/#'+token+'\n',18779),token);assert.equal(pairingToken('http://127.0.0.1:18769/#'+token,18779),undefined);assert.equal(pairingToken('http://127.0.0.1:18779/#short',18779),undefined);});
test('late playback health rejects silent-stop and capture overflow regressions',()=>{const healthy={playing:true,error:null,capture_dropped_frames:0,underruns:5};assertTransportHealthy(healthy,'test');for(const patch of [{playing:false},{error:'capture overflow'},{capture_dropped_frames:1},{underruns:-1}])assert.throws(()=>assertTransportHealthy({...healthy,...patch},'test'));assert.throws(()=>assertTransportHealthy(undefined,'test'));});
test('PCM and SpectroStream latency trials use the same isolated synth options',()=>{
 const common=['--queue','1','--deep-lookahead','1','--latency-trials','8'];
 for(const extras of [['--single-instrument','1','--listen','1'],['--spectro-worker','codec.py']]){
  const options=parseOptions([...common,...extras]);
  assert.equal(options.singleInstrument,true);
  assert.equal(options.liveMidi,true);
  assert.equal(options.latencyTrials,8);
  assert.match(options.report,/^(local-pcm|spectrostream)-key-to-audio\.json$/);
 }
 assert.throws(()=>parseOptions(common),/single instrument/);
 assert.throws(()=>parseOptions([...common,'--single-instrument','1','--delay-ms','12']),/without simulated/);
 assert.throws(()=>parseOptions(['--latency-trials','21']),/between 1 and 20/);
});
test('latency worklet latches the first actual rendered sample without changing PCM',()=>{
 const source=fs.readFileSync(path.join(__dirname,'../../../Platform/Browser/AudioWorklet.mjs'),'utf8');
 let Worklet;
 vm.runInNewContext(instrumentWorklet(source),{AudioWorkletProcessor:class{},currentFrame:512,
  registerProcessor(name,implementation){assert.equal(name,'mirror-output');Worklet=implementation;}});
 const shared=new SharedArrayBuffer(16+8*8);
 const control=new Int32Array(shared,0,4);
 new Float32Array(shared,16).set([0,0,0,0.25,0.5,0]);
 control.set([0,3,0,-1]);
 const result=[[new Float32Array(4),new Float32Array(4)]];
 const worklet=new Worklet({processorOptions:{shared,capacity:8}});
 assert.equal(worklet.process([],result),true);
 assert.deepEqual([...result[0][0]],[0,0,0.5,0]);
 assert.deepEqual([...result[0][1]],[0,0.25,0,0]);
 assert.deepEqual([...control],[3,3,1,-515]);
 assert.deepEqual(summarizeTrials([{keyToOutputMs:22},{keyToOutputMs:12}]),{count:2,minMs:12,medianMs:17,maxMs:22});
});
