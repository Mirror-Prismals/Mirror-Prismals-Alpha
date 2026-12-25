#!/usr/bin/env python3
"""Package the existing game's runtime data, never USER or credentials."""
from pathlib import Path
import json, shutil
root=Path(__file__).resolve().parents[2]
out=root/'output/browser-game'
out.mkdir(parents=True,exist_ok=True)
files=set()
for folder in ['Systems','Procedures','BaseSystem','Art/AudioWorkstation','Themes']:
    base=root/folder
    if base.exists():
        for p in base.rglob('*'):
            if p.is_file() and (p.suffix in ['.json','.catalog','.wgsl','.rgba','.rgba8','.rgba32f','.bin','.glb','.ck','.wav','.txt','.opus'] or 'Fonts' in p.parts):
                # Raw authoring exports and per-frame image previews aren't runtime data.
                if any(x in p.parts for x in ['frames','node_modules','native','vendor']):continue
                files.add(p)
for name in ['BaseSystem/circuit_breaker.json','Mods/enabled.json','Procedures/Assets/PauseMenu/title_logo.png','Procedures/Title/mirror.png']:
    if (root/name).exists():files.add(root/name)
entries=[]
for p in sorted(files):
    rel=p.relative_to(root)
    target=out/'assets'/rel
    target.parent.mkdir(parents=True,exist_ok=True)
    if not target.exists() or target.stat().st_mtime_ns!=p.stat().st_mtime_ns:shutil.copy2(p,target)
    entries.append({'path':rel.as_posix(),'bytes':p.stat().st_size})
(out/'assets.json').write_text(json.dumps(entries,separators=(',',':')))
for p in (root/'Platform/Browser').glob('*.mjs'):
    if '.test.' not in p.name:shutil.copy2(p,out/p.name)
shutil.copytree(root/'BuildSupport/browser/runtime/node_modules/@bjorn3/browser_wasi_shim/dist',out/'wasi',dirs_exist_ok=True)
licenses=out/'licenses'
licenses.mkdir(exist_ok=True)
for source,name in [
    (root/'Audio/native/CHUCK-LICENSE.MIT','ChucK-MIT.txt'),
    (root/'BuildSupport/Licenses/libsndfile-NOTICE.txt','libsndfile-NOTICE.txt'),
    (root/'BuildSupport/Licenses/LGPL-2.1.txt','libsndfile-LGPL-2.1.txt'),
    (root/'BuildSupport/Licenses/GSM-COPYRIGHT.txt','GSM-COPYRIGHT.txt'),
    (root/'BuildSupport/Licenses/AlegreyaSans-OFL.txt','AlegreyaSans-OFL.txt'),
    (root/'BuildSupport/browser/runtime/node_modules/@bjorn3/browser_wasi_shim/LICENSE-MIT','browser_wasi_shim-MIT.txt'),
]:
    shutil.copy2(source,licenses/name)
wasm=root/'target/wasm32-wasip1/release/wormwood.wasm'
if wasm.exists():shutil.copy2(wasm,out/'mirror.wasm')
for name in ['index.html','Browser.css','StartupLogo.webp']:
    p=root/'Platform/Browser'/name
    if p.exists():shutil.copy2(p,out/name)
print(f'{len(entries)} game assets, {sum(e["bytes"] for e in entries)/1024**2:.1f} MiB; loaded on demand in the game worker')

for name in ['chuck.mjs','chuck.wasm']:
    p=root/'output/browser-chuck'/name
    if p.exists():shutil.copy2(p,out/name)
