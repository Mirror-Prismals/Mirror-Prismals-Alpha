import subprocess,os,time,re,json,urllib.request,struct
from pathlib import Path
root=Path(__file__).resolve().parents[2]
log_path=root/'output/session-host/stream-check.log'
with log_path.open('w') as log:
 p=subprocess.Popen([str(root/'target/release/wormwood'),'--session-host',str(root/'output/session-host/test-session.wormwood'),'--seconds','30'],stdout=log,stderr=log,env=dict(os.environ,WORMWOOD_OUTPUT_ROOT='/private/tmp/mirror-host-validation',WORMWOOD_REMOTE_PORT='18749'))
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
  req('/command',{'action':'play'});count=0;peak=0;packets=[]
  for _ in range(40):
   b=req('/audio');assert len(b)%8==0;count+=len(b)//8;packets.append(len(b)//8)
   peak=max(peak,max((abs(x[0]) for x in struct.iter_unpack('<f',b)),default=0));time.sleep(.04)
  report={'received_stereo_frames':count,'peak':peak,'packets':packets,'authenticated':True};print(json.dumps(report));(root/'output/session-host/stream.json').write_text(json.dumps(report,indent=2));assert count>0 and peak>0
 finally:
  if p.poll() is None:
   try:p.wait(timeout=35)
   except subprocess.TimeoutExpired:p.terminate();p.wait()
