#!/usr/bin/env python3
from pathlib import Path
import argparse, subprocess, os, concurrent.futures, shutil, tempfile
root=Path(__file__).resolve().parents[2]
sdk=Path(os.environ.get('MIRROR_EMSDK','/private/tmp/mirror-emsdk'))/'upstream/emscripten'
default_out=root/'output/browser-chuck'
parser=argparse.ArgumentParser(description='Build the standalone browser ChucK module.')
parser.add_argument('--output-dir',type=Path,default=default_out)
parser.add_argument('--source-dir',type=Path,
                    help='Rebuild from a separate ChucK source tree into an isolated output directory.')
args=parser.parse_args()
out=args.output_dir.resolve()
if args.source_dir is not None and out==default_out.resolve():
 parser.error('--source-dir requires a separate --output-dir')
source=args.source_dir.resolve() if args.source_dir is not None else root/'Audio/native/chuck'
if not (source/'chuck.cpp').is_file() or not (source/'util_sndfile.c').is_file():
 parser.error('The source directory must contain chuck.cpp and util_sndfile.c.')
out.mkdir(parents=True,exist_ok=True)
bridge=root/'Audio/native/ChuckBridge.cpp'
bridge_stage=None
if args.source_dir is not None:
 # ChuckBridge uses quoted "chuck/..." includes. A temporary sibling
 # selects the replacement tree's headers during the isolated build.
 bridge_stage=tempfile.TemporaryDirectory(prefix='chuck-bridge-',dir=out)
 stage=Path(bridge_stage.name)
 (stage/'chuck').symlink_to(source,target_is_directory=True)
 bridge=Path(shutil.copy2(bridge,stage))
files=sorted(source.glob('*.cpp'))+[bridge]+[source/n for n in ['chuck_yacc.c','util_network.c','util_raw.c','util_xforms.c','util_sndfile.c']]
files=[p for p in files if p.name not in ['chuck_otf.cpp','chuck_shell.cpp']]
flags=['-O2','-DMAX_PATH=4096','-D__DISABLE_HID__','-D__DISABLE_MIDI__','-D__DISABLE_OPSC__','-D__DISABLE_OTF_SERVER__','-D__DISABLE_SERIAL__','-D__DISABLE_SHELL__','-D__DISABLE_NETWORK__','-I'+str(source),'-fexceptions']
def compile(p):
 obj=out/(p.name+'.o')
 if args.source_dir is None and obj.exists() and obj.stat().st_mtime>p.stat().st_mtime:return obj
 command=[str(sdk/('em++' if p.suffix=='.cpp' else 'emcc')),*flags]
 if p.suffix=='.cpp':command+=['-std=c++17']
 subprocess.run(command+['-c',str(p),'-o',str(obj)],check=True)
 return obj
try:
 with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
  objects=list(pool.map(compile,files))
finally:
 if bridge_stage is not None:
  bridge_stage.cleanup()
exports=['_mirror_chuck_open','_mirror_chuck_close','_mirror_chuck_run','_mirror_chuck_active','_mirror_chuck_compile','_mirror_chuck_remove','_malloc','_free']
import json
subprocess.run([str(sdk/'em++'),*[str(p) for p in objects],'-O2','-fexceptions','-sMODULARIZE=1','-sEXPORT_ES6=1','-sENVIRONMENT=worker','-sALLOW_MEMORY_GROWTH=1','-sEXPORTED_RUNTIME_METHODS=["FS","UTF8ToString","stringToUTF8","lengthBytesUTF8","HEAPU8","HEAPF32"]','-sEXPORTED_FUNCTIONS='+json.dumps(exports),'-o',str(out/'chuck.mjs')],check=True)
