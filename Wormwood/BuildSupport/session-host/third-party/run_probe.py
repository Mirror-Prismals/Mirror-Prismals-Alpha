#!/usr/bin/env python3
"""Bounded no-editor smoke test of two already-installed third-party VST3s."""
from pathlib import Path
import argparse,json,os,plistlib,subprocess,tempfile,time
ROOT=Path(__file__).resolve().parents[3]
parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument('--probe',type=Path,default=Path('/private/tmp/mirror-third-party-probe'))
parser.add_argument('--output',type=Path,required=True)
a=parser.parse_args();a.output.mkdir(parents=True,exist_ok=True);a.output.chmod(0o700)
results=[]
user=a.output/'user';user.mkdir(exist_ok=True);user.chmod(0o700);(user/'USER_VST3').mkdir(exist_ok=True)
for name,kind in [('SyndtSphere','instrument'),('Spinn','effect')]:
 bundle=Path('/Library/Audio/Plug-Ins/VST3')/(name+'.vst3')
 info=plistlib.loads((bundle/'Contents/Info.plist').read_bytes())
 link=user/'USER_VST3'/(name+'.vst3')
 if link.is_symlink():
  if link.resolve()!=bundle.resolve():raise RuntimeError('Unexpected existing test link')
 elif link.exists():raise RuntimeError('Refusing to replace existing test data')
 else:link.symlink_to(bundle,target_is_directory=True)
 logfile=a.output/(name+'.log');started=time.monotonic()
 with logfile.open('wb') as log:
  logfile.chmod(0o600)
  try:
   done=subprocess.run([str(a.probe.resolve()),str(ROOT),str(user),name,kind,str((a.output/(name+'.wormwood')).resolve())],stdout=log,stderr=subprocess.STDOUT,timeout=45)
   status='passed' if done.returncode==0 else 'failed'
  except subprocess.TimeoutExpired:status='timed_out'
 result={'plugin':name,'version':info.get('CFBundleShortVersionString'),'status':status,'elapsed_seconds':round(time.monotonic()-started,3)}
 if status=='passed':
  for line in logfile.read_text(errors='replace').splitlines():
   try:
    data=json.loads(line)
    if isinstance(data,dict) and data.get('plugin')==name:result.update(data)
   except ValueError:pass
 fixture=a.output/(name+'.wormwood')
 if fixture.exists():fixture.chmod(0o600);result['private_fixture']=fixture.name
 results.append(result)
(a.output/'results.json').write_text(json.dumps({'scope':'selected installed VST3 native clone/DSP smoke test; no editors or audio device','controlled_user_root':str(user.resolve()),'results':results},indent=2)+'\n')
print(json.dumps(results))
