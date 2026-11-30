#!/usr/bin/env python3
"""Exercise PDC clock/bypass behavior in the real native host using isolated CLAP fixtures."""
import argparse
from pathlib import Path
import subprocess
import tempfile

ROOT=Path(__file__).resolve().parents[2]
p=argparse.ArgumentParser(description=__doc__)
p.add_argument('--native-library',type=Path,help='Reuse a freshly built libwormwood_plugins.a')
a=p.parse_args()
def run(command):subprocess.run([str(x) for x in command],cwd=ROOT,check=True)
with tempfile.TemporaryDirectory(prefix='mirror-pdc-') as d:
    out=Path(d)
    library=a.native_library.resolve() if a.native_library else out/'native/libwormwood_plugins.a'
    if not a.native_library:
        run(['cmake','-S','Audio/Plugins','-B',out/'native','-DCMAKE_BUILD_TYPE=Release','-DCMAKE_OSX_DEPLOYMENT_TARGET=13.0'])
        run(['cmake','--build',out/'native','--parallel','4'])
    fixture=out/'USER_CLAP/Timing.clap/Contents/MacOS/Timing'
    fixture.parent.mkdir(parents=True)
    run(['xcrun','clang++','-std=c++17','-dynamiclib','-IAudio/Plugins/vendor/clap/include','BuildSupport/Workstation/plugin_latency_fixture.cpp','-o',fixture])
    run(['xcrun','clang++','-std=c++17','-O2','-IAudio/Plugins/native','-IAudio/Plugins/vendor','BuildSupport/Workstation/test_plugin_delay_compensation.mm',library,'-framework','Cocoa','-framework','AudioToolbox','-framework','AudioUnit','-framework','CoreFoundation','-o',out/'probe'])
    run([out/'probe',out])
