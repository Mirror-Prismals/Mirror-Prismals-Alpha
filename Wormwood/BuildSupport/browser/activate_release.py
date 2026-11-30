#!/usr/bin/env python3
"""Run on the origin after upload; verify every public file before activation."""
from pathlib import Path
import hashlib, json, os, sys

release=sys.argv[1]
if len(release)!=20 or any(c not in '0123456789abcdef' for c in release):raise SystemExit('Invalid release')
staging=Path('/opt/mirror/web/releases')/release
expected=json.loads(Path('/opt/mirror/web-release-manifest.json').read_text())
for name,digest in expected.items():
    rel=Path(name)
    if rel.is_absolute() or '..' in rel.parts:raise SystemExit('Unsafe manifest path')
    file=staging/rel
    if not file.is_file() or file.is_symlink():raise SystemExit('Missing or unsafe release file: '+name)
    if hashlib.sha256(file.read_bytes()).hexdigest()!=digest:raise SystemExit('Release checksum mismatch: '+name)
entry=Path('/opt/mirror/web/index.final.html').read_bytes()
if ('/releases/'+release+'/').encode() not in entry:raise SystemExit('Entry/release mismatch')
public=Path('/var/www/mirror');target=public/'releases'/release
if target.exists():raise SystemExit('Release already published; verify it instead of replacing it')
os.rename(staging,target)
# Scope public readability to this verified release; never change /opt/mirror.
for path in [target,*target.rglob('*')]:path.chmod(0o755 if path.is_dir() else 0o644)
(public/'index.next.html').write_bytes(entry)
(public/'index.next.html').chmod(0o644)
os.replace(public/'index.next.html',public/'index.html')
print(json.dumps({'release':release,'verified_files':len(expected),'root':str(public)}))
