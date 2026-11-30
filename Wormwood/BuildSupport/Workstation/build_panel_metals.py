"""Offline separation of existing brushed-metal pixels into finish and fine grain.
No lighting is evaluated. The runtime samples the grain at one texel per point.
"""
import json
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
SOURCE=ROOT/'Art/AudioWorkstation/Baked/Clips'
DEST=ROOT/'Art/AudioWorkstation/Baked/PanelMetals'

def smooth(source,w,h,r=6):
    horizontal=bytearray(source);out=bytearray(source);span=2*r+1
    for y in range(h):
        for c in range(3):
            at=y*w*4+c
            total=sum(source[at+max(0,min(w-1,x))*4] for x in range(-r,r+1))
            for x in range(w):
                horizontal[at+x*4]=round(total/span)
                total+=source[at+min(w-1,x+r+1)*4]-source[at+max(0,x-r)*4]
    for x in range(w):
        for c in range(3):
            at=x*4+c
            total=sum(horizontal[at+max(0,min(h-1,y))*w*4] for y in range(-r,r+1))
            for y in range(h):
                out[at+y*w*4]=round(total/span)
                total+=horizontal[at+min(h-1,y+r+1)*w*4]-horizontal[at+max(0,y-r)*w*4]
    return out

def main():
    original=SOURCE.joinpath('images.rgba8').read_bytes();catalog=json.loads(SOURCE.joinpath('manifest.json').read_text())
    output=bytearray();entries=[]
    for e in catalog['entries']:
        w,h=e['width'],e['height'];start=e['offset']*4;pixels=original[start:start+w*h*4];base=smooth(pixels,w,h)
        base_info=[len(output)//4,w,h,0];output.extend(base)
        # Only solid material: no perforations, rounded corners or border highlights.
        x0,x1=128,w-128;y0,y1=100,220
        grain=bytearray()
        for y in range(y0,y1):
            for x in range(x0,x1):
                i=(y*w+x)*4
                grain.extend(max(0,min(255,128+(pixels[i+c]-base[i+c])*4)) for c in range(3))
                grain.append(255)
        grain_info=[len(output)//4,x1-x0,y1-y0,0];output.extend(grain)
        entries.append({'name':e['name'],'base':base_info,'grain':grain_info})
    DEST.mkdir(parents=True,exist_ok=True)
    DEST.joinpath('images.rgba8').write_bytes(output)
    DEST.joinpath('manifest.json').write_text(json.dumps({'schema':1,'source':'Baked/Clips/images.rgba8','grain_scale':0.25,'entries':entries},indent=2)+'\n')
    print(f'Prepared {len(entries)} panel finishes ({len(output)} bytes) from existing baked pixels.')
if __name__=='__main__':main()
