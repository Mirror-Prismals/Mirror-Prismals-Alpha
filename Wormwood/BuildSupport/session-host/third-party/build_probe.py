#!/usr/bin/env python3
"""Link the small probe to an already-built native host library; never run Cargo."""
from pathlib import Path
import argparse,subprocess
root=Path(__file__).resolve().parents[3]
p=argparse.ArgumentParser(description=__doc__);p.add_argument('--output',type=Path,required=True);a=p.parse_args()
libs=list((root/'target/debug/build').glob('wormwood-*/out/plugin-native/libwormwood_plugins.a'))
if not libs:raise SystemExit('Build the native host first; no cached plug-in library was found.')
library=max(libs,key=lambda f:f.stat().st_mtime_ns)
a.output.parent.mkdir(parents=True,exist_ok=True)
subprocess.run(['xcrun','clang++','-std=c++17','-O2','-I'+str(root/'Audio/Plugins/native'),'-I'+str(root/'Audio/Plugins/vendor'),str(Path(__file__).with_name('probe.mm')),str(library),'-framework','Cocoa','-framework','AudioToolbox','-framework','AudioUnit','-framework','CoreFoundation','-o',str(a.output)],check=True)
print(a.output)
