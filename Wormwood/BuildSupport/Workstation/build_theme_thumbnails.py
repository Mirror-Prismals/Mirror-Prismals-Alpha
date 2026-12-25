#!/usr/bin/env python3
"""Compose settings thumbnails from immutable baked art; never trace lighting.
Run explicitly after changing theme/artwork assets. Uses only Python stdlib.
"""
import array, base64, json, math, struct, zlib
from pathlib import Path
ROOT = Path(__file__).resolve().parents[2]
ART = ROOT / 'Art/AudioWorkstation'
THEMES = ART / 'CardinalThemes'
W, H = 360, 200

def floats(path):
    data = array.array('f'); data.frombytes(path.read_bytes()); return data

lut = floats(ART / 'GemPanels/GemPanels_AgX.bin')
manifest = json.loads((ART / 'Baked/manifest.json').read_text())
baked = floats(ART / 'Baked/images.rgba32f')
entries = {e['name']: e for e in manifest['entries']}

def display(rgb):
    matrix = ((.5593711333,.3047833466,.1358455605),(.0762207055,.7879717701,.1358074662),(.0655267118,.1645467546,.7699265017))
    p = [max(0., min(1., math.log2(max(1.17549435e-38, sum(a*b for a,b in zip(row,rgb))))*.0400000028+.498957247))*56 for row in matrix]
    lo = [int(x) for x in p]; f = [x-y for x,y in zip(p,lo)]; order=sorted(range(3),key=lambda i:f[i],reverse=True)
    corners=[lo.copy()]
    for axis in order:
        point=corners[-1].copy();point[axis]=min(56,point[axis]+1);corners.append(point)
    weights=[1-f[order[0]],f[order[0]]-f[order[1]],f[order[1]]-f[order[2]],f[order[2]]]
    out=[sum(lut[((c[2]*57+c[1])*57+c[0])*4+k]*weight for c,weight in zip(corners,weights)) for k in range(3)]
    return [max(0,min(255,round((1.055*v-.055 if v**2.4>.00303993467 else v**2.4*12.9232101)*255))) for v in out]

# Display transform each source pixel once, shared by all monthly themes.
converted={}
banks={'Ruby':(entries,baked)}
def source(name,bank='Ruby'):
    key=(bank,name)
    if key in converted:return converted[key]
    if bank not in banks:
        if bank!='CandyShell':raise ValueError('Unsupported artwork bank: '+bank)
        folder=ART/bank/'Baked'
        m=json.loads((folder/'manifest.json').read_text())
        banks[bank]=({e['name']:e for e in m['entries']},floats(folder/'images.rgba32f'))
    bank_entries,bank_pixels=banks[bank]
    e=bank_entries[name];n=e['edge'];pixels=bytearray(n*n*4)
    for y in range(n):
        for x in range(n):
            at=(e['offset']+y*n*2+x)*4; dst=(y*n+x)*4
            linear_material=round(bank_pixels[at+n*4+1]) in e.get('preserved_linear_materials',[])
            rgb=bank_pixels[at:at+3]
            color=([max(0,min(255,round(c*255))) for c in rgb]
                   if e.get('display_encoded',False) and not linear_material else display(rgb))
            pixels[dst:dst+4]=bytes(color+[255 if bank_pixels[at+3]>.005 and bank_pixels[at+n*4+3]>.5 else 0])
    converted[key]=(pixels,n,n);return converted[key]

def png(pixels):
    def chunk(t,b):return struct.pack('>I',len(b))+t+b+struct.pack('>I',zlib.crc32(t+b))
    raw=b''.join(b'\0'+pixels[y*W*3:(y+1)*W*3] for y in range(H))
    return b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>2I5B',W,H,8,2,0,0,0))+chunk(b'IDAT',zlib.compress(raw,9))+chunk(b'IEND',b'')

def transport_ink(glyph, x, y, size):
    # Cardinal's Glyph.frag draws the same-sized square, circle and equilateral triangles.
    radius=size*.5
    if glyph == 'transport_stop':
        return max(abs(x),abs(y))<=radius
    if glyph == 'transport_record':
        return x*x+y*y<=radius*radius
    if glyph == 'transport_rewind':
        if abs(x+size*.42)<=size*.027 and abs(y)<=radius:
            return True
        x=size*.18-x
    depth=size*math.sqrt(3)/2
    tip=depth*2/3
    return -depth/3<=x<=tip and abs(y)<=radius*(tip-x)/depth

def target_value(theme, field, key, default=None):
    overrides = theme.get(field, {})
    if key in overrides:
        return overrides[key]
    matches = [(len(pattern)-1, value) for pattern, value in overrides.items()
               if pattern.endswith('*') and key.startswith(pattern[:-1])]
    return max(matches, key=lambda match: match[0])[1] if matches else default

# Sample newer Studio finishes from the same offline material bank as the DAW.
pair_folder = ART / 'Baked/PanelMaterialPairs'
pair_entries = json.loads((pair_folder/'manifest.json').read_text())['entries']
pair_pixels = (pair_folder/'images.rgba8').read_bytes()

def material_style(theme, key):
    kind, ident = key.split(':', 1)
    panel = {'panel_top':0, 'panel_bottom':1, 'panel_left':2, 'panel_right':3}
    style = {}
    if kind == 'panel':
        panels = (theme.get('visual_layers') or {}).get('panels', [])
        if panel[ident] < len(panels):
            style = panels[panel[ident]]
    geometry = {1:'classic-native', 2:'porcelain'}.get(style.get('geometry'), 'gem')
    geometry = {'classic-minimal':'classic-native', 'porcelain':'porcelain', 'gem':'gem'}.get(
        target_value(theme, 'element_geometry', key), geometry)
    if geometry == 'classic-native' and kind == 'button':
        geometry = 'classic-native-button'
    material = {2:'gem',3:'ink',4:'metal',5:'porcelain',7:'matte-plum',8:'porcelain-colored',
                1:'rainbow',6:'amethyst-dye',10:'ink-black',11:'classic-painted'}.get(style.get('surface'))
    material = {'gem':'gem','liquid-ink':'ink','brushed-aluminum':'metal','porcelain':'porcelain',
                'velvet-plum':'matte-plum','porcelain-colored':'porcelain-colored',
                'liquid-ink-black':'ink-black','classic-painted':'classic-painted','rainbow':'rainbow','amethyst-dye':'amethyst-dye','original':None}.get(
        target_value(theme, 'element_materials', key), material)
    return geometry, material

def material_pair(geometry, material, rect):
    if not material:
        return None
    matches = [e for e in pair_entries if e['geometry']==geometry and e['material']==material]
    if not matches:
        matches = [e for e in pair_entries if e['material']==material]
    if not matches:
        return None
    e = min(matches, key=lambda e: abs(math.log(e['aspect']/(rect[2]/rect[3]))))
    start = e['offset']*4
    return pair_pixels[start:start+e['width']*e['height']*4],e['width'],e['height']

liquid_folder = ART/'Baked/LiquidInk'
liquid_manifest = json.loads((liquid_folder/'manifest.json').read_text())
liquid_entry = next(e for e in liquid_manifest['entries'] if e['name']=='liquid-ink-carrier')
liquid_pixels = (liquid_folder/'liquid-ink.rgba8').read_bytes()
rainbow_corners = [[0.5+0.5*math.sin(i+c) for c in (0,2,4)] for i in range(4)]

def material_paint(rgb, material, theme, key, u, v):
    # Static pigment compositing from the production shader's authored inputs.
    # Never attempt to reproduce the editable stage lighting in a catalog card.
    brightness = max(rgb)/255
    if material=='rainbow':
        weights = [1-u,u-v,v,0] if u>=v else [1-v,0,u,v-u]
        return [min(255,round(255*sum(w*c[i] for w,c in zip(weights,rainbow_corners))*max(.25,min(1.5,brightness*1.4)))) for i in range(3)]
    if material=='amethyst-dye':
        w,h=liquid_entry['width'],liquid_entry['height']
        at=(liquid_entry['offset']+int((.22+v*.56)*h)*w+int((.08+u*.84)*w))*4
        return [min(255,round(c*max(.3,min(1.7,brightness*1.5)))) for c in liquid_pixels[at:at+3]]
    if material=='classic-painted':
        kind, ident = key.split(':',1)
        color = bytes.fromhex(theme.get(ident+'_button' if kind=='button' else ident,theme.get(kind,'D8D3C8FF')))[:3]
        relief = sum(c*w for c,w in zip(rgb,(.2126,.7152,.0722)))/255
        return [round(c*relief) for c in color]
    return rgb

def compose(theme, *, classic=False):
    bg=theme.get('plain_background_color',theme.get('background','201924FF')) if theme.get('workspace_background')=='plain' else theme.get('background','201924FF'); color=tuple(bytes.fromhex(bg)[:3]);canvas=bytearray(color*(W*H))
    atlas=None; folder=THEMES/'Baked'/theme['name']
    if (folder/'manifest.json').exists():
        m=json.loads((folder/'manifest.json').read_text());atlas=((folder/'images.rgba8').read_bytes(),m['entries'])
    def paint(x,y,rgb,alpha):
        dst=(y*W+x)*3
        canvas[dst:dst+3]=bytes(round(c*alpha+canvas[dst+i]*(1-alpha)) for i,c in enumerate(rgb))

    def classic_face(kind,ident,rect):
        left,top,width,height=rect
        depth=3 if kind=='button' else 2
        key=ident+'_button' if kind=='button' else ident
        r,g,b,a=bytes.fromhex(theme.get(key,theme[kind]))
        front=(r,g,b)
        top_face=tuple(min(255,round(c+255*.10)) for c in front)
        left_face=tuple(max(0,round(c-255*.03)) for c in front)
        for iy in range(-depth,height):
            for ix in range(-depth,width):
                if iy<0 and iy<=ix<width+iy:
                    rgb=top_face
                elif ix<0 and ix<iy<height+ix:
                    rgb=left_face
                elif ix>=0 and iy>=0:
                    rgb=front
                else:
                    continue
                paint(left+ix,top+iy,rgb,a/255)
        if kind=='button':
            glyph=bytes.fromhex(theme[ident+'_glyph'])
            glyph_size=min(width,height)*.68
            for iy in range(height):
                for ix in range(width):
                    if transport_ink(ident,ix+.5-width/2,iy+.5-height/2,glyph_size):
                        paint(left+ix,top+iy,glyph[:3],glyph[3]/255)

    def draw(name,key,rect):
        kind,ident=key.split(':',1); dim=target_value(theme,'element_dimensions',key,theme.get('presentation','2d'))
        if classic and kind in ('panel','button'):
            classic_face(kind,ident,rect)
            return
        geometry,material=material_style(theme,key) if kind in ('panel','button') else (None,None)
        image=material_pair(geometry,material,rect)
        uses_pair=image is not None
        if image is None and dim=='2d' and atlas:
            matches=[e for e in atlas[1] if e['key']==key]
            if matches:
                e=min(matches,key=lambda e:abs(math.log(e['aspect']/(rect[2]/rect[3]))));n=e['edge'];raw=atlas[0];pixels=b''.join(raw[(e['offset']+y*e['stride'])*4:(e['offset']+y*e['stride']+n)*4] for y in range(n));image=(pixels,n,n)
        if image is None and dim=='3d':image=source(name,theme.get('artwork_bank','Ruby'))
        tint=bytes.fromhex(theme.get('gem_color','FF0000FF'))[:3] if not uses_pair and dim=='3d' and theme.get('artwork_bank') is None else None
        for yy in range(rect[3]):
            for xx in range(rect[2]):
                if image:
                    data,iw,ih=image;at=(int(yy/rect[3]*ih)*iw+int(xx/rect[2]*iw))*4;rgb=list(data[at:at+3]);alpha=data[at+3]/255
                    if tint:
                        red=max(0,rgb[0]-max(rgb[1:]));rgb=[rgb[0]-red+red*tint[0]/255,rgb[1]+red*tint[1]/255,rgb[2]+red*tint[2]/255]
                else:
                    rgb=list(bytes.fromhex(theme.get(ident+'_button' if kind=='button' else ident,theme.get(kind,'D8D3C8FF')))[:3]);alpha=1
                rgb=material_paint(rgb,material,theme,key,xx/rect[2],yy/rect[3])
                paint(rect[0]+xx,rect[1]+yy,rgb,alpha)
        if kind=='button' and (dim=='2d' or uses_pair or material in ('rainbow','amethyst-dye')):
            glyph=bytes.fromhex(theme.get(ident+'_glyph','FFFFFFFF'))
            for yy in range(rect[3]):
                for xx in range(rect[2]):
                    if transport_ink(ident,xx+.5-rect[2]/2,yy+.5-rect[3]/2,min(rect[2:])*.68):
                        paint(rect[0]+xx,rect[1]+yy,glyph[:3],glyph[3]/255)
    draw('Panel0','panel:panel_top',(4,4,352,32))
    draw('Panel2','panel:panel_left',(4,40,64,156))
    draw('Panel3','panel:panel_right',(292,40,64,156))
    draw('Panel1','panel:panel_bottom',(74,146,212,50))
    for i,(name,key) in enumerate([('GemButton_Rewind','transport_rewind'),('GemButton_Stop','transport_stop'),('GemButton_Record','transport_record'),('GemButton_Play','transport_play')]):draw(name,'button:'+key,(98+i*42,6,28,28))
    for i in range(3):
        draw('GemMeter_Ivory' if theme.get('artwork_bank')=='CandyShell' else 'GemFader_Ivory','surface:meter_default' if theme.get('artwork_bank')=='CandyShell' else 'surface:fader_housing_default',(302+i*16,61,13,117))
        draw('TapeClip_Long','surface:clip_default:midi',(80+i*22,53+i*29,145,20))
    return base64.b64encode(png(canvas)).decode()

if __name__=='__main__':
    previews={p.stem:compose(json.loads(p.read_text())) for p in sorted(THEMES.glob('*.json'))}
    previews['Classic Minimal']=compose(json.loads((THEMES/'Default.json').read_text()),classic=True)
    pending=THEMES/'thumbnails.catalog.tmp'
    pending.write_text(json.dumps(previews,separators=(',',':'))+'\n')
    pending.replace(THEMES/'thumbnails.catalog')
    print(f'Built {len(previews)} theme thumbnails')
