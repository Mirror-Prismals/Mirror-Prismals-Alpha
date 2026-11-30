#!/usr/bin/env python3
"""Build Prismals independently and stage a loadable native package."""
from pathlib import Path
import argparse,os,platform,shutil,subprocess
ROOT=Path(__file__).resolve().parent
p=argparse.ArgumentParser(description=__doc__);p.add_argument('--output',type=Path,default=ROOT/'output/prismals');a=p.parse_args()
env=os.environ.copy();env.setdefault('CARGO_BUILD_JOBS','1')
subprocess.run(['cargo','build','--offline','--locked','--release'],cwd=ROOT,env=env,check=True)
suffix='prismals.dll' if platform.system()=='Windows' else 'libprismals.dylib' if platform.system()=='Darwin' else 'libprismals.so'
a.output.mkdir(parents=True,exist_ok=True)
shutil.copytree(ROOT/'Package',a.output,dirs_exist_ok=True);
target=Path(env.get('CARGO_TARGET_DIR',ROOT/'target'))
if not target.is_absolute():target=ROOT/target
shutil.copy2(target/'release'/suffix,a.output/suffix)
if platform.system()=='Darwin':
 subprocess.run(['install_name_tool','-id','@rpath/'+suffix,str(a.output/suffix)],check=True)
 subprocess.run(['codesign','--force','--sign','-',str(a.output/suffix)],check=True)
for directory in ['src','BuildSupport']:
 shutil.copytree(ROOT/directory,a.output/'Source'/directory,dirs_exist_ok=True,ignore=shutil.ignore_patterns('__pycache__'))
shutil.copytree(ROOT/'Art/Wildlife/SilverSpiderCrab',a.output/'Source/Art/Wildlife/SilverSpiderCrab',dirs_exist_ok=True)
shutil.copytree(ROOT/'Art/Nightworld',a.output/'Source/Art/Nightworld',dirs_exist_ok=True,ignore=shutil.ignore_patterns('*.blend1'))
# Public source snapshots intentionally omit first-party README/license files
# until those documents are ready. Third-party notices remain mandatory.
shutil.copy2(ROOT/'THIRD_PARTY_NOTICES.md',a.output/'THIRD_PARTY_NOTICES.md')
for name in ['LICENSE','README.md']:
 if (ROOT/name).is_file():shutil.copy2(ROOT/name,a.output/name)
if (ROOT/'Assets').exists():shutil.copytree(ROOT/'Assets',a.output/'Assets',dirs_exist_ok=True)
print(a.output.resolve())
