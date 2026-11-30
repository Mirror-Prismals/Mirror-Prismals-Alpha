#!/usr/bin/env python3
"""Native framebuffer checks for the independently recolorable clip interior."""
import json, os, subprocess
from pathlib import Path

ROOT=Path(__file__).resolve().parents[2]
OUT=ROOT/'output/liquid-ink-colors/checks';OUT.mkdir(parents=True,exist_ok=True)
base={k:v for k,v in os.environ.items() if not k.startswith('WORMWOOD_')}
base.update(WORMWOOD_ASSET_ROOT=str(ROOT),WORMWOOD_THEME='ruby-3d',WORMWOOD_FULLSCREEN='0',
    WORMWOOD_WORKSTATION_SIZE='1512x800',WORMWOOD_WORKSTATION_RETINA='0',
    WORMWOOD_BUBBLE_ART_TIME='0',WORMWOOD_WORKSTATION_FFT_CHECK='overview',RUST_MIN_STACK='33554432')
rig=[0.,0.,1.,1.,1.,1.,1.,1.,0.,0.,0.];lights=[rig.copy()for _ in range(3)]
lights[1][0]=148.32;lights[1][1]=-85.
reference=None;report=[]
for name,color in [('burgundy',0x371d2e),('ocean',0x175880),('forest',0x20533e),('white',0xffffff),('black',0)]:
    destination=OUT/name;destination.mkdir(exist_ok=True)
    settings={'version':2,'theme':'ruby-3d','waveform_palette':'cardinal','waveform_color_revision':2,
        'clip_finish':'liquid-ink','liquid_ink_color':f'#{color:06X}','lightbox':{'enabled':True,'lights':lights}}
    path=destination/'settings.json';path.write_text(json.dumps(settings))
    env=dict(base,WORMWOOD_SETTINGS_PATH=str(path),WORMWOOD_OUTPUT_ROOT=str(destination),WORMWOOD_USER_ROOT=str(destination/'user'))
    with (destination/'run.log').open('w')as log:
        subprocess.run([str(ROOT/'target/release/wormwood'),'--check-arrangement','WebGPU'],cwd=ROOT,env=env,stdout=log,stderr=subprocess.STDOUT,check=True,timeout=180)
    subprocess.run(['sips','-s','format','png',str(destination/'triangle-WebGPU.ppm'),'--out',str(destination/'native.png')],check=True,stdout=subprocess.DEVNULL)
    frame=json.loads((destination/'workstation-optical-frame.json').read_text());rows=frame['rows']
    assert rows[253][3]==color
    rows[253][3]=0
    raw=(destination/'triangle-WebGPU.ppm').read_bytes();header=raw.split(b'\n',3);pixels=header[3]
    width,height=map(int,header[1].split());assert len(pixels)==width*height*3
    changed=0
    if reference:
        previous,original=reference;assert previous==rows,'Color changed source/geometry packets'
        mpp=1.3/height;rectangles=[]
        for i in range(int(rows[248][0])):
            at=int(rows[248][1])+i*3;p,tree,size=rows[at:at+3]
            if tree[3]<=.5:continue
            left=width/2+p[0]/mpp;top=height/2-(p[1]+size[1]*p[3]*.5)/mpp
            rectangles.append((left,top,left+size[0]*p[3]/mpp,top+size[1]*p[3]/mpp))
        outside=0
        for i in range(width*height):
            if original[i*3:i*3+3]==pixels[i*3:i*3+3]:continue
            changed+=1;x,y=i%width,i//width
            if not any(a-1<=x<=c+1 and b-1<=y<=d+1 for a,b,c,d in rectangles):outside+=1
        assert changed>100,'Color did not affect the image'
        assert outside==0,f'Color changed {outside} pixels outside clips'
        a,b,c,d=rectangles[-1];probe=(int(b+4)*width+int((a+c)/2))*3
        assert pixels[probe:probe+3]==original[probe:probe+3],'Color changed the porcelain rim'
    else:reference=(rows,pixels)
    status=json.loads((destination/'workstation-shader-WebGPU.json').read_text())['baked_images']
    assert status['runtime_optical_bakes']==0 and status['runtime_optical_resolves']==0 and not status['missing_art']
    report.append({'color':name,'rgb':f'#{color:06X}','changed_channels':changed,'source_and_geometry_unchanged':True,'capture':str(destination/'native.png')})
    print('VERIFIED',name,flush=True)
(OUT/'verification.json').write_text(json.dumps(report,indent=2)+'\n')
