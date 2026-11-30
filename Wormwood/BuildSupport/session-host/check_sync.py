import subprocess,os,time,re,json,urllib.request,struct
from pathlib import Path
root=Path(__file__).resolve().parents[2]
log_path=root/'output/session-host/stream-check.log'
with log_path.open('w') as log:
 p=subprocess.Popen([str(root/'target/release/wormwood'),'--session-host',str(root/'output/session-host/test-session.wormwood'),'--seconds','12'],stdout=log,stderr=log,env=dict(os.environ,WORMWOOD_OUTPUT_ROOT='/private/tmp/mirror-host-validation',WORMWOOD_REMOTE_PORT='18749'))
 def req(path,body=None):
  return urllib.request.urlopen(urllib.request.Request('http://127.0.0.1:18749'+path,data=json.dumps(body).encode() if body else None,headers={'Authorization':'Bearer '+token,**({'Content-Type':'application/json'} if body else {})}),timeout=3).read()
 try:
  for _ in range(100):
   m=re.search(r'/#([a-f0-9]{48})',log_path.read_text())
   if m:break
   time.sleep(.1)
  token=m[1]
  for _ in range(100):
   if json.loads(req('/status')).get('available'):break
   time.sleep(.1)
  envelope=json.loads(req('/session'));project=envelope['project'];project['tracks']['host-midi']['name']='Updated from browser'
  update={'revision':envelope['revision'],'project':project}
  accepted=json.loads(req('/session-update',update));assert accepted.get('ok'),accepted
  conflict=json.loads(req('/session-update',update));assert conflict.get('ok') is False,conflict
  current=json.loads(req('/session'));assert current['revision']==1;assert current['project']['tracks']['host-midi']['name']=='Updated from browser'
  report={'accepted':accepted,'staleRejected':conflict,'hostName':current['project']['tracks']['host-midi']['name']};print(json.dumps(report));(root/'output/session-host/sync.json').write_text(json.dumps(report,indent=2))

 finally:
  if p.poll() is None:
   try:p.wait(timeout=35)
   except subprocess.TimeoutExpired:p.terminate();p.wait()
