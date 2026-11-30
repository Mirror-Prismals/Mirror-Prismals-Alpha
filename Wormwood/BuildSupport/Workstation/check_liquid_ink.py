#!/usr/bin/env python3
"""Capture the real WebGPU DAW and compare Liquid Ink's source packets to metal."""
import argparse, json, os, subprocess
from pathlib import Path

ROOT=Path(__file__).resolve().parents[2]
parser=argparse.ArgumentParser()
parser.add_argument('--engine',type=Path,default=ROOT/'target/release/wormwood')
parser.add_argument('--assets',type=Path,default=ROOT)
parser.add_argument('--output',type=Path,default=ROOT/'output/liquid-ink-engine/checks')
args=parser.parse_args();output=args.output.resolve();output.mkdir(parents=True,exist_ok=True)
rig=[0.,0.,1.,1.,1.,1.,1.,1.,0.,0.,0.]
lights=[rig.copy() for _ in range(3)];lights[1][0]=148.32;lights[1][1]=-85.
base={k:v for k,v in os.environ.items() if not k.startswith('WORMWOOD_')}
base.update(WORMWOOD_ASSET_ROOT=str(args.assets.resolve()),WORMWOOD_THEME='ruby-3d',
    WORMWOOD_FULLSCREEN='0',WORMWOOD_WORKSTATION_SIZE='1512x800',WORMWOOD_WORKSTATION_RETINA='0',
    WORMWOOD_BUBBLE_ART_TIME='0',RUST_MIN_STACK='33554432')
report=[]
for zoom in ['overview','close','samples']:
    packets=[]
    for finish in ['aluminum','liquid-ink']:
        destination=output/(zoom+'-'+finish);destination.mkdir(exist_ok=True)
        pref=destination/'settings.json'
        pref.write_text(json.dumps({'version':2,'theme':'ruby-3d','waveform_palette':'cardinal',
            'waveform_color_revision':2,'spectral_clips':False,'clip_finish':finish,
            'lightbox':{'enabled':True,'lights':lights}}))
        env=dict(base,WORMWOOD_SETTINGS_PATH=str(pref),WORMWOOD_OUTPUT_ROOT=str(destination),
            WORMWOOD_USER_ROOT=str(destination/'user'),WORMWOOD_WORKSTATION_FFT_CHECK=zoom)
        with (destination/'run.log').open('w') as log:
            subprocess.run([str(args.engine.resolve()),'--check-arrangement','WebGPU'],cwd=ROOT,
                env=env,stdout=log,stderr=subprocess.STDOUT,check=True,timeout=180)
        subprocess.run(['sips','-s','format','png',str(destination/'triangle-WebGPU.ppm'),
            '--out',str(destination/'native.png')],stdout=subprocess.DEVNULL,check=True)
        rows=json.loads((destination/'workstation-optical-frame.json').read_text())['rows']
        assert rows[253][1]==(2 if finish=='liquid-ink' else 0)
        rows[253][1]=0;packets.append(rows)
    assert packets[0]==packets[1],f'{zoom}: changing finish changed waveform/geometry packets'
    report.append({'zoom':zoom,'source_and_geometry_identical':True,
        'native_capture':str(output/(zoom+'-liquid-ink')/'native.png')})
    print('VERIFIED',zoom,flush=True)
(output/'verification.json').write_text(json.dumps({'cases':report},indent=2)+'\n')
