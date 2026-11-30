#!/usr/bin/env python3
"""Render actual track colors through the native WebGPU DAW, with isolated data."""
import argparse, json, os, subprocess
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
p=argparse.ArgumentParser(description=__doc__)
p.add_argument('--output',type=Path,default=ROOT/'output/track-colors/checks')
p.add_argument('--engine',type=Path,default=ROOT/'target/release/wormwood')
p.add_argument('--zoom',choices=['overview','samples'],default='overview')
a=p.parse_args();out=a.output.resolve();out.mkdir(parents=True,exist_ok=True)
rig=[0.,0.,1.,1.,1.,1.,1.,1.,0.,0.,0.];lights=[rig.copy() for _ in range(3)]
lights[1][0]=148.32;lights[1][1]=-85.
settings=out/'settings.json'
settings.write_text(json.dumps({'version':2,'theme':'ruby-3d','waveform_palette':'cardinal','waveform_color_revision':2,'clip_finish':'liquid-ink','lightbox':{'enabled':True,'lights':lights}}))
env={k:v for k,v in os.environ.items() if not k.startswith('WORMWOOD_')}
env.update(WORMWOOD_ASSET_ROOT=str(ROOT),WORMWOOD_THEME='ruby-3d',WORMWOOD_FULLSCREEN='0',
    WORMWOOD_WORKSTATION_SIZE='1512x1000',WORMWOOD_WORKSTATION_RETINA='0',WORMWOOD_BUBBLE_ART_TIME='0',
    WORMWOOD_WORKSTATION_FFT_CHECK=a.zoom,WORMWOOD_WORKSTATION_TRACK_COLOR_CHECK='1',
    WORMWOOD_TRACK_COLOR_PROJECT=str(out/'Track Colors.wormwood'),WORMWOOD_SETTINGS_PATH=str(settings),
    WORMWOOD_USER_ROOT=str(out/'user'),WORMWOOD_OUTPUT_ROOT=str(out),RUST_MIN_STACK='33554432')
with (out/'run.log').open('w') as log:
    subprocess.run([str(a.engine.resolve()),'--check-arrangement','WebGPU'],cwd=ROOT,env=env,stdout=log,stderr=subprocess.STDOUT,check=True,timeout=180)
subprocess.run(['sips','-s','format','png',str(out/'triangle-WebGPU.ppm'),'--out',str(out/'native.png')],check=True,stdout=subprocess.DEVNULL)
project=json.loads((out/'Track Colors.wormwood').read_text())
rows=json.loads((out/'workstation-optical-frame.json').read_text())['rows']
header=rows[248];labels=int(header[2]);markers=[rows[labels+i*2][0] for i in range(int(header[0]))]
colors=[0x371d2e,0x329b9c,0x8665bd]
for i,color in enumerate(colors):
    assert project['tracks'][f'color-track-{i}']['color']==color
    assert markers.count(-float(color+1))>=2,'Missing matching handle/clip color words'
status=json.loads((out/'workstation-shader-WebGPU.json').read_text())['baked_images']
assert status['runtime_optical_bakes']==0 and status['runtime_optical_resolves']==0 and not status['missing_art']
(out/'verification.json').write_text(json.dumps({'zoom':a.zoom,'colors':[f'#{x:06X}' for x in colors],
    'matching_handle_clip_words':True,'runtime_optics':False,'native_capture':str(out/'native.png')},indent=2)+'\n')
print('Verified native track colors:',out/'native.png')
