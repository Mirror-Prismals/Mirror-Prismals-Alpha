"""Finish a private Windows QA package. Run on a fresh copy after package_windows.py.
For public redistribution review the JACK2/PortAudio/ASIO license, source
distribution and notice requirements first. This tool does not publish."""
import argparse,os,subprocess,shutil,wave,hashlib,json
from pathlib import Path

def prepare(root,jack,client,decoder):
 app=root/'Mirror'
 if not (app/'bin/Mirror.exe').is_file():raise ValueError('Expected a staged Mirror package')
 dst=app/'bin/audio'
 (dst/'jack').mkdir(exist_ok=True,parents=True)
 for src,rel in [(jack/'jackd.exe','jackd.exe'),(jack/'libjackserver64.dll','libjackserver64.dll'),
                 (jack/'jack/jack_portaudio.dll','jack/jack_portaudio.dll'),(client,'libjack64.dll')]:
  shutil.copyfile(src,dst/rel)
 for tree in (app/'assets/Procedures/Title',root/'Prismals/Assets/Procedures/Title'):
  for track in tree.glob('*.opus'):
   wav=track.with_suffix('.opus.wav')
   decoder(track,wav)
   with wave.open(str(wav),'rb') as f:
    if (f.getnchannels(),f.getframerate(),f.getsampwidth())!=(2,48000,2) or f.getnframes()==0:
     raise ValueError(wav)
 launcher=app/'Mirror.cmd'
 s=launcher.read_text('ascii')
 start=s.index('set "PATH=%~dp0bin;')
 end=s.index('cd /d "%~dp0assets"',start)
 s=s[:start]+r'''set "PATH=%~dp0bin;%~dp0bin\audio;%PATH%"
if not defined WORMWOOD_JACK_LIBRARY set "WORMWOOD_JACK_LIBRARY=%~dp0bin\audio\libjack64.dll"
if not defined WORMWOOD_JACKD set "WORMWOOD_JACKD=%~dp0bin\audio\jackd.exe"
'''+s[end:]
 launcher.write_text(s,encoding='ascii',newline='\r\n')
 (app/'Mirror-Focusrite.cmd').write_text(r'''@echo off
setlocal
set "WORMWOOD_JACK_DEFAULT_OUTPUT=ASIO::Focusrite USB ASIO"
call "%~dp0Mirror.cmd" %*
''',encoding='ascii',newline='\r\n')
 # Explorer launches the GUI executable. Command files remain optional CLI
 # helpers for device overrides and older mod launchers.
 subprocess.run(['powershell.exe','-NoProfile','-ExecutionPolicy','Bypass','-File',
                 str(Path(__file__).with_name('build_launcher.ps1')),'-App',str(app)],check=True)
 (app/'INSTALL.txt').write_text("""Mirror Windows - private audio test

Double-click Mirror.exe to open the workstation.

Playback requires JACK. The private QA package includes JACK2. Use Mirror-Focusrite.cmd for the Focusrite USB ASIO driver at 256 frames. A Vulkan driver is required. If JACK fails to open, playback remains unavailable.
For optional Prismals use Prismals/Launch with Mirror.cmd. Use a disposable world for QA. Do not publish this package.
""",encoding='ascii')
 provenance=app/'release-provenance.json'
 data=json.loads(provenance.read_text('utf-8-sig'))
 data.pop('patch_sha256',None)
 data.pop('source_commit',None)
 data.update(status='Private Windows QA5 audio test, unpublished',base='Windows QA3',assets='QA3 and stereo PCM title sidecars',
   external_runtime=['Vulkan graphics driver','Hardware drivers for selected device'],
   engine_sha256=hashlib.sha256((app/'bin/Mirror.exe').read_bytes()).hexdigest(),
   audio_runtime={p.relative_to(app).as_posix():hashlib.sha256(p.read_bytes()).hexdigest() for p in dst.rglob('*') if p.is_file()})
 provenance.write_text(json.dumps(data,indent=2))
def convert(src,dst):
 subprocess.run(['ffmpeg','-nostdin','-v','error','-y','-i',str(src),'-vn','-ar','48000','-ac','2','-c:a','pcm_s16le',str(dst)],check=True)
if __name__=='__main__':
 p=argparse.ArgumentParser()
 p.add_argument('stage',type=Path)
 p.add_argument('--jack',type=Path,default=Path(r'C:\Program Files\JACK2'))
 p.add_argument('--client',type=Path,default=Path(r'C:\Windows\libjack64.dll'))
 args=p.parse_args()
 prepare(args.stage,args.jack,args.client,convert)
