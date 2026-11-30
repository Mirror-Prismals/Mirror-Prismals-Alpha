#!/usr/bin/env python3
"""Verify a separately built package against a Mirror executable, without graphics."""
import argparse,json,os,subprocess,tempfile
from pathlib import Path
ROOT=Path(__file__).resolve().parent
p=argparse.ArgumentParser(description=__doc__)
p.add_argument('--engine',type=Path,required=True)
p.add_argument('--assets',type=Path,default=ROOT.parent/'Wormwood')
p.add_argument('--package',type=Path,default=ROOT/'output/prismals')
a=p.parse_args();engine=a.engine.resolve();package=a.package.resolve()
env=os.environ.copy()
for key in ['MIRROR_MODS','MIRROR_MOD_PATH']:
 env.pop(key,None)
asset_root=a.assets.resolve()
env['WORMWOOD_ASSET_ROOT']=str(asset_root)
mod_args=[] if package.parent==asset_root/'Mods' else ['--mod-dir',str(package)]
with tempfile.TemporaryDirectory(prefix='mirror-mod-verification-') as directory:
 env['WORMWOOD_OUTPUT_ROOT']=directory
 def run(*args):
  result=subprocess.run([str(engine),*args],env=env,check=True,capture_output=True,text=True,timeout=120)
  return json.loads(result.stdout)
 inventory=run(*mod_args,'--list-mods')
 assert inventory['enabled']==[],inventory
 assert any(m['id']=='prismals' for m in inventory['available']),inventory
 base=run(*mod_args,'--inspect-world')
 mod=run(*mod_args,'--mod','prismals','--inspect-world')
 assert base['theatre']['ready'] and mod['theatre']['ready']
 assert base['theatre']['origin']==mod['theatre']['origin']
 assert base['theatre']['computer']==mod['theatre']['computer']
 for feature in ['town','waterpark','nightworld']:
  assert base[feature] is False,(feature,base)
  assert mod[feature] is True,(feature,mod)
 assert mod['vertices']>base['vertices']>0
 identity=run(*mod_args,'--mod','prismals','--inspect-mod-system','PrismalsSystem.Describe')
 assert identity['id']=='prismals',identity
 print(json.dumps({'result':'passed','base_vertices':base['vertices'],'prismals_vertices':mod['vertices'],'theatre_unchanged':True,'native_system':identity['id']},indent=2))
