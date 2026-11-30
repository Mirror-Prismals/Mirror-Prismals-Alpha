#!/usr/bin/env python3
"""Sign a staged app inside-out using an existing Developer ID identity."""
import argparse,plistlib,subprocess,json,hashlib
from pathlib import Path
parser=argparse.ArgumentParser();parser.add_argument('app',type=Path);parser.add_argument('--identity',required=True);args=parser.parse_args()
app=args.app.resolve(strict=True);mac=app/'Contents/MacOS';frameworks=app/'Contents/Frameworks'
engine=app.parent/'engine-entitlements.plist';engine.write_bytes(plistlib.dumps({'com.apple.security.cs.disable-library-validation':True,'com.apple.security.device.audio-input':True}))
audio=app.parent/'audio-entitlements.plist';audio.write_bytes(plistlib.dumps({'com.apple.security.device.audio-input':True}))
def sign(path,entitlements=None):
 command=['codesign','--force','--options','runtime','--timestamp','--sign',args.identity]
 if entitlements:command+=['--entitlements',str(entitlements)]
 subprocess.run(command+[str(path)],check=True)
for path in sorted(frameworks.iterdir()):
 if path.is_file():sign(path,audio if path.name=='jackd' else None)
for path in sorted(mac.iterdir()):
 if path.is_file() and path.name!='Wormwood':sign(path,engine if path.name=='wormwood-engine' else None)
# Developer ID signing changes the executable's bytes. Bind the final signed
# engine, not the earlier ad-hoc binary, before sealing the outer app resources.
metadata=app/'Contents/Resources/build-info.json'
info=json.loads(metadata.read_text())
info['engine_sha256']=hashlib.sha256((mac/'wormwood-engine').read_bytes()).hexdigest()
metadata.write_text(json.dumps(info,indent=2)+'\n')
sign(app)
subprocess.run(['codesign','--verify','--deep','--strict','--verbose=2',str(app)],check=True)
print('Developer ID signature verified. Notarization and runtime checks are separate.')
