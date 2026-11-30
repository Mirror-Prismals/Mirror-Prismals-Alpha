#!/usr/bin/env python3
"""Build an immutable static release; never copy saves, diagnostics or source."""
from pathlib import Path
import concurrent.futures, gzip, hashlib, json, shutil

root=Path(__file__).resolve().parents[2]
source=root/'output/browser-game'
output=root/'output/browser-deploy'
catalog=json.loads((source/'assets.json').read_text())
files=[Path('index.html'),Path('Browser.css'),Path('StartupLogo.webp'),Path('assets.json'),Path('mirror.wasm'),Path('chuck.wasm')]
files += [p.relative_to(source) for p in source.glob('*.mjs') if '.test.' not in p.name]
files += [p.relative_to(source) for p in (source/'wasi').glob('*.js')]
files += [p.relative_to(source) for p in (source/'licenses').glob('*.txt')]
files += [Path('assets')/entry['path'] for entry in catalog]
identity=hashlib.sha256()
for rel in sorted(set(files)):
    if rel.is_absolute() or '..' in rel.parts or (source/rel).is_symlink():raise ValueError('Unsafe release path')
    identity.update(str(rel).encode());identity.update(hashlib.sha256((source/rel).read_bytes()).digest())
release=identity.hexdigest()[:20]
destination=output/'releases'/release
destination.mkdir(parents=True,exist_ok=True)
def copy(rel):
    target=destination/rel;target.parent.mkdir(parents=True,exist_ok=True)
    shutil.copy2(source/rel,target)
    if target.stat().st_size>=1024 and rel.suffix not in {'.png','.jpg','.jpeg','.webp','.opus'}:
        data=target.read_bytes();compressed=gzip.compress(data,compresslevel=6,mtime=0)
        if len(compressed)<len(data)*0.94:target.with_name(target.name+'.gz').write_bytes(compressed)
with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:list(pool.map(copy,sorted(set(files))))
index=(source/'index.html').read_text().replace('<head>',f'<head><base href="/releases/{release}/">',1)
(output/'index.html').write_text(index)
(output/'release.json').write_text(json.dumps({'release':release,'files':len(set(files)),'url':'https://mirror.prismals.net/'},indent=2)+'\n')
print(json.dumps({'release':release,'directory':str(destination),'files':len(set(files))}))
