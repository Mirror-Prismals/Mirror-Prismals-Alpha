#!/usr/bin/env python3
"""Bundle the established macOS runtime set into a newly staged Mirror app."""
import argparse,hashlib,json,plistlib,re,shutil,subprocess
from pathlib import Path
from license_materials import stage_runtime_licenses
parser=argparse.ArgumentParser();parser.add_argument('app',type=Path)
parser.add_argument('--jack-prefix',type=Path,required=True,help='Reviewed source-built JACK without Berkeley DB')
parser.add_argument('--source-materials',type=Path,required=True,help='Directory with matching JACK/Aften source and rebuild instructions')
args=parser.parse_args()
app=args.app.resolve(strict=True);contents=app/'Contents';frameworks=contents/'Frameworks'
if not (contents/'MacOS/wormwood-engine').is_file():raise SystemExit('Not a staged Mirror app')
frameworks.mkdir(exist_ok=True)
jack=args.jack_prefix.resolve(strict=True)
roots=[Path('/opt/homebrew/lib/libglfw.dylib'),Path('/opt/homebrew/lib/libwgpu_native.dylib'),jack/'lib/libjack.dylib',jack/'bin/jackd',jack/'lib/jack/jack_coreaudio.so',Path('/opt/homebrew/lib/libopus.dylib')]
def run(*args):return subprocess.check_output(args,text=True).strip()
def dependencies(path):
 # otool -L also lists LC_ID_DYLIB. It is an identity, not a dependency;
 # source-built plug-ins can retain a build-tree ID different from their path.
 ids=set(run('otool','-D',str(path)).splitlines()[1:])
 return [name for line in run('otool','-L',str(path)).splitlines()[1:]
         if (name:=line.strip().split(' (compatibility',1)[0]) not in ids]
def external(name):return name.startswith('/') and not name.startswith(('/usr/lib/','/System/Library/'))
mapping={};pending=roots[:]
while pending:
 source=pending.pop(0).resolve(strict=True)
 if source.name.startswith('libdb'):
  raise RuntimeError('Berkeley DB is not an approved proprietary distribution dependency')
 if source in mapping:continue
 destination=frameworks/source.name
 if destination in mapping.values():raise RuntimeError('Runtime name collision')
 mapping[source]=destination
 pending.extend(Path(dep) for dep in dependencies(source) if external(dep))
for source,destination in mapping.items():shutil.copy2(source,destination);destination.chmod(destination.stat().st_mode|0o200)
for source,destination in mapping.items():
 for dep in dependencies(source):
  if external(dep):subprocess.run(['install_name_tool','-change',dep,'@loader_path/'+mapping[Path(dep).resolve()].name,str(destination)],check=True,capture_output=True)
 if destination.suffix in ('.dylib','.so'):subprocess.run(['install_name_tool','-id','@loader_path/'+destination.name,str(destination)],check=True,capture_output=True)
 if any(external(dep) for dep in dependencies(destination)):raise RuntimeError('Unbundled dependency')
# Preserve the exact packaged dependency closure's notices and build metadata.
# This is pre-signing evidence, not license clearance or corresponding source.
stage_runtime_licenses({s:d for s,d in mapping.items() if jack not in s.parents}, app)
materials=args.source_materials.resolve(strict=True)
for required in ['jack2-v1.9.22.tar.gz','aften-0.0.8.tar.bz2','aften.rb','BUILD.txt','JACK-COPYING']:
 if not (materials/required).is_file():raise RuntimeError('Missing runtime source material: '+required)
shutil.copytree(materials,contents/'Resources/RuntimeSources/JACK',dirs_exist_ok=True)
launcher=contents/'MacOS/Wormwood';native=contents/'MacOS/Wormwood-native'
if native.exists():raise RuntimeError('Runtime already bundled')
launcher.rename(native)
launcher.write_text('''#!/bin/sh
BASE=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
export WORMWOOD_GLFW_LIBRARY="$BASE/Frameworks/'''+mapping[roots[0].resolve()].name+'''"
export WORMWOOD_WEBGPU_LIBRARY="$BASE/Frameworks/'''+mapping[roots[1].resolve()].name+'''"
export WORMWOOD_JACK_LIBRARY="${WORMWOOD_JACK_LIBRARY:-$BASE/Frameworks/'''+mapping[roots[2].resolve()].name+'''}"
export WORMWOOD_OPUS_LIBRARY="${WORMWOOD_OPUS_LIBRARY:-$BASE/Frameworks/libopus.0.dylib}"
export WORMWOOD_JACKD="${WORMWOOD_JACKD:-$BASE/Frameworks/jackd}"
export JACK_DRIVER_DIR="${JACK_DRIVER_DIR:-$BASE/Frameworks}"
export JACK_INTERNAL_DIR="${JACK_INTERNAL_DIR:-$BASE/Frameworks}"
exec "$BASE/MacOS/Wormwood-native" "$@"
''');launcher.chmod(0o755)
# A developer's installed runtime can require a newer OS than the launcher.
# Declare the actual bundled floor so older Macs get a clear compatibility
# message instead of launching into a missing-symbol failure.
info_path=contents/'Info.plist';info=plistlib.loads(info_path.read_bytes())
versions=[info.get('LSMinimumSystemVersion','13.0')]
for binary in [native,contents/'MacOS/wormwood-engine',contents/'MacOS/mirror-sync-host',*mapping.values()]:
 versions.extend(re.findall(r'\bminos\s+(\d+(?:\.\d+)+)',run('xcrun','vtool','-show-build',str(binary))))
info['LSMinimumSystemVersion']=max(versions,key=lambda version:tuple(int(v) for v in version.split('.')))
info_path.write_bytes(plistlib.dumps(info))
report=[{'source':str(source),'bundled':str(destination.relative_to(app)),'sha256':hashlib.sha256(destination.read_bytes()).hexdigest()} for source,destination in mapping.items()]
(app.parent/'runtime-manifest.json').write_text(json.dumps(report,indent=2)+'\n')
shutil.copy2(app.parent/'runtime-manifest.json',contents/'Resources/RuntimeSources/JACK/runtime-manifest.json')
print(f'Bundled {len(mapping)} runtime files. Signing is a separate step.')
