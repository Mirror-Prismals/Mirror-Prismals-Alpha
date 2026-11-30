from pathlib import Path
import json,hashlib,shutil,subprocess
root=Path('/var/www/mirror');state=Path('/opt/mirror/sync-pilot');manifest=json.loads((state/'web-preview-manifest.json').read_text());index=root/'index.html';preview=root/'sync-preview/index.html'
sha=lambda p:hashlib.sha256(p.read_bytes()).hexdigest()
if sha(index)!=manifest['public_root_sha256']:raise SystemExit('Public entry changed since verification; not replacing it')
expected=manifest['preview_release']
if ('/releases/'+expected+'/').encode() not in preview.read_bytes():raise SystemExit('Preview entry differs from verified release')
backup=state/('root-index-before-account-'+expected+'.html');shutil.copy2(index,backup)
tmp=index.with_suffix('.account-new');tmp.write_bytes(preview.read_bytes());tmp.chmod(0o644);tmp.replace(index)
(state/'account-root-deployment.json').write_text(json.dumps({'release':expected,'previous_entry_sha256':manifest['public_root_sha256'],'new_entry_sha256':sha(index),'backup':str(backup)},indent=2)+'\n')
print(json.dumps({'release':expected,'root_and_preview_match':sha(index)==sha(preview)}))
