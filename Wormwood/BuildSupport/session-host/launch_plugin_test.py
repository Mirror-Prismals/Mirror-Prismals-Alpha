#!/usr/bin/env python3
"""Launch the built, isolated local plug-in preview. Never build on user startup."""
from pathlib import Path
import argparse,os,subprocess,socket,time,re,uuid,selectors,json,threading,urllib.request,webbrowser

MAX_PROJECT_BYTES=64*1024*1024

def parse_args(argv=None):
 p=argparse.ArgumentParser(description=__doc__)
 p.add_argument('--headless',action='store_true');p.add_argument('--no-browser',action='store_true');p.add_argument('--seconds',type=int,default=86400)
 p.add_argument('--project',type=Path,help='Read this project and host a private disposable copy; never edit the original')
 p.add_argument('--plugin-root',type=Path,help='Existing controlled USER root for selected native plug-in discovery')
 args=p.parse_args(argv)
 if not 1<=args.seconds<=86400:p.error('seconds must be 1..86400')
 return args

def prepare_project(source,destination,extend_default=False):
 source=source.resolve(strict=True)
 if not source.is_file() or source.stat().st_size>MAX_PROJECT_BYTES:raise ValueError('Choose a project file no larger than 64 MiB.')
 try:data=json.loads(source.read_text())
 except (ValueError,UnicodeError):raise ValueError('The selected file is not a valid project JSON document.') from None
 if not isinstance(data,dict) or data.get('version')!=1:raise ValueError('The selected file is not a supported Mirror project.')
 if extend_default:
  data['clips']['audio-clip']['loop_range']=[0,1];data['clips']['audio-clip']['content']['Audio']['duration']=60
  data['clips']['midi-clip']['content']['Midi']['quarters']=120;data['clips']['midi-clip']['content']['Midi']['notes'][0]['length']=120
 with destination.open('x') as output:json.dump(data,output)
 destination.chmod(0o600)
 return destination

def run():
 args=parse_args()
 root=Path(__file__).resolve().parents[2];folder=root/'output/remote-plugin-manual'/uuid.uuid4().hex
 fixture=args.project or root/'output/session-host/remote-plugin-fixture.wormwood';engine=root/'target/debug/wormwood'
 plugin_root=args.plugin_root.resolve(strict=True) if args.plugin_root else folder/'USER'
 if args.plugin_root and not plugin_root.is_dir():raise ValueError('The selected plug-in USER root must be a directory.')
 if not engine.exists() or not fixture.exists():raise RuntimeError('The local test build is not ready. Ask Codex to prepare it.')
 for port in (18769,8771):
  try:
   with socket.socket() as check:check.bind(('127.0.0.1',port))
  except OSError:raise RuntimeError(f'Another test uses port {port}. Close that test and try again.')
 folder.mkdir(parents=True);folder.chmod(0o700);project=prepare_project(fixture,folder/'Test.wormwood',extend_default=args.project is None)
 if not args.plugin_root:plugin_root.mkdir()
 env=os.environ.copy();env.update(WORMWOOD_ASSET_ROOT=str(root),WORMWOOD_OUTPUT_ROOT=str(folder),WORMWOOD_USER_ROOT=str(plugin_root),WORMWOOD_REMOTE_PORT='18769',WORMWOOD_PLUGIN_BRIDGE='1');env.pop('MIRROR_SYNC_RELAY',None)
 host=server=None
 try:
  print('Starting your disposable desktop plug-in test…',flush=True)
  host=subprocess.Popen(['/bin/zsh','-c','ulimit -s 65520; exec "$@"','mirror-plugin-preview',str(engine),'--session-sync-host' if args.headless else '--session-host-screen',str(project),'--seconds',str(args.seconds)],cwd=root,env=env,stdout=subprocess.DEVNULL,stderr=subprocess.PIPE,text=True)
  selector=selectors.DefaultSelector();selector.register(host.stderr,selectors.EVENT_READ);token=None;deadline=time.monotonic()+20
  while time.monotonic()<deadline and host.poll() is None:
   for key,_ in selector.select(.2):
    match=re.search(r'http://127\.0\.0\.1:18769/#([a-f0-9]{48})',key.fileobj.readline())
    if match:token=match.group(1);break
   if token:break
  selector.close()
  if not token:raise RuntimeError('The desktop test host did not start. No personal project was changed.')
  # Drain warnings so a full child pipe cannot stall DSP. Never log pairing keys.
  def drain():
   for _ in host.stderr:pass
  threading.Thread(target=drain,daemon=True).start()
  server=subprocess.Popen(['python3',str(root/'BuildSupport/browser/serve.py')],cwd=root,env={**env,'MIRROR_BROWSER_PORT':'8771','MIRROR_LOCAL_HOST_PORT':'18769','MIRROR_LOCAL_PLUGIN_BRIDGE':'1'},stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
  for _ in range(40):
   try:
    with urllib.request.urlopen('http://127.0.0.1:8771/',timeout=.5) as response:
     if response.status==200:break
   except OSError:time.sleep(.1)
  else:raise RuntimeError('The local WebDAW did not start.')
  url='http://127.0.0.1:8771/?local-preview=1#local-host='+token
  print('\nReady — no account or payment required for this local test.\n'+url,flush=True)
  if not args.no_browser:webbrowser.open(url)
  print('\n1. Click Connect. Mirror opens the desktop project and reconnects automatically.\n2. Enable desktop plug-ins, then Start Mirror.\n3. Rewind and Play to hear the test; turn desktop plug-ins off/on to compare.\n\nClose the black host window or press Control-C here to stop.\nYour real projects are untouched; this is local-only experimental software.\n',flush=True)
  host.wait()
 finally:
  for child in (host,server):
   if child and child.poll() is None:
    child.terminate()
    try:child.wait(timeout=3)
    except subprocess.TimeoutExpired:child.kill();child.wait()
if __name__=='__main__':
 try:run()
 except KeyboardInterrupt:pass
 except Exception as error:raise SystemExit(str(error))
