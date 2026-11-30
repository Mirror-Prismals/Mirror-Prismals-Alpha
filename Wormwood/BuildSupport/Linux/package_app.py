#!/usr/bin/env python3
"""Package the normal Linux engine and shared desktop assets, never player data."""
from pathlib import Path
import argparse,json,os,re,shutil,subprocess,sys,tempfile,hashlib
ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/'BuildSupport'))
from package_assets import stage_runtime_assets

def required(path):
    path=Path(path)
    if not path.is_file():raise RuntimeError(f'Missing runtime material: {path}')
    return path

def package(engine,output,patcher):
    output=output.resolve();output.mkdir(parents=True,exist_ok=True)
    tools=Path.home()/'MirrorTools'
    with tempfile.TemporaryDirectory(prefix='.mirror-build-',dir=output) as temporary:
        app=Path(temporary)/'Mirror';binary=app/'bin';libs=app/'lib';assets=app/'assets'
        binary.mkdir(parents=True);libs.mkdir()
        target=binary/'mirror';shutil.copy2(required(engine),target);target.chmod(0o755)
        # readelf resolves the exact dynamic sound-file ABI used by this build.
        dynamic=subprocess.check_output(['readelf','-d',str(engine)],text=True)
        search=[]
        for line in dynamic.splitlines():
            if '(RUNPATH)' in line or '(RPATH)' in line:
                match=re.search(r'\[(.*?)\]',line)
                if match:search.extend(match[1].split(':'))
        native=next((Path(p)/'libmirror_sndfile.so' for p in search if p.startswith('/') and (Path(p)/'libmirror_sndfile.so').is_file()),None)
        if native is None:raise RuntimeError('Rebuild normally with the replaceable Linux sound-file runtime')
        runtime={'libmirror_sndfile.so':native,'libwgpu_native.so':Path(os.environ['WORMWOOD_WEBGPU_LIBRARY']),'libglfw.so.3':Path(os.environ['WORMWOOD_GLFW_LIBRARY'])}
        for name,source in runtime.items():shutil.copy2(required(source),libs/name)
        subprocess.run([str(patcher),'--set-rpath','$ORIGIN/../lib',str(target)],check=True)
        stage_runtime_assets(ROOT,assets)
        materials=app/'RuntimeSources/libsndfile';materials.mkdir(parents=True)
        for name in ['util_sndfile.c','util_sndfile.h','chuck_def.h']:shutil.copy2(ROOT/'Audio/native/chuck'/name,materials/name)
        for name in ['LGPL-2.1.txt','GSM-COPYRIGHT.txt','libsndfile-NOTICE.txt']:shutil.copy2(ROOT/'BuildSupport/Licenses'/name,materials/name)
        (materials/'BUILD.txt').write_text('Build a compatible replacement on Linux:\ncc -shared -fPIC -O3 -I. util_sndfile.c -lm -o libmirror_sndfile.so\nReplace lib/libmirror_sndfile.so in your copy of Mirror. You may modify these LGPL components and reverse engineer Mirror as necessary to debug those modifications. Mirror terms do not restrict these rights.\n')
        licenses=assets/'ThirdPartyLicenses'
        for name,source in [('GLFW-LICENSE.md',tools/'glfw-3.4/LICENSE.md'),('wgpu-LICENSE.MIT',tools/'runtime-licenses/wgpu-LICENSE.MIT'),('wgpu-LICENSE.APACHE',tools/'runtime-licenses/wgpu-LICENSE.APACHE')]:shutil.copy2(required(source),licenses/name)
        shutil.copy2(ROOT/'Art/AppIcon/Ruby.png',app/'Mirror.png')
        (app/'Mirror').write_text('''#!/usr/bin/env bash
set -euo pipefail
mirror_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
export WORMWOOD_ASSET_ROOT="$mirror_dir/assets"
export WORMWOOD_OUTPUT_ROOT="${WORMWOOD_OUTPUT_ROOT:-${XDG_STATE_HOME:-$HOME/.local/state}/MirrorPrismals/Diagnostics}"
export WORMWOOD_USER_ROOT="${WORMWOOD_USER_ROOT:-${XDG_DATA_HOME:-$HOME/.local/share}/MirrorPrismals/USER}"
export WORMWOOD_WEBGPU_LIBRARY="$mirror_dir/lib/libwgpu_native.so"
export WORMWOOD_GLFW_LIBRARY="$mirror_dir/lib/libglfw.so.3"
export WORMWOOD_VULKAN_LIBRARY=libvulkan.so.1
export LD_LIBRARY_PATH="$mirror_dir/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
if [[ -z "${WORMWOOD_JACK_LIBRARY:-}" ]]; then
 export WORMWOOD_JACK_LIBRARY=libjack.so.0
 if [[ -S "${XDG_RUNTIME_DIR:-/run/user/$(id -u)}/pipewire-0" && -f /usr/lib/x86_64-linux-gnu/pipewire-0.3/jack/libjack.so.0 ]]; then
  export WORMWOOD_JACK_LIBRARY=/usr/lib/x86_64-linux-gnu/pipewire-0.3/jack/libjack.so.0
 fi
fi
export WORMWOOD_JACK_SERVER="${WORMWOOD_JACK_SERVER:-default}"
mkdir -p "$WORMWOOD_OUTPUT_ROOT" "$WORMWOOD_USER_ROOT"
if [[ $# -eq 0 ]]; then set -- --title WebGPU; fi
exec "$mirror_dir/bin/mirror" "$@"
''');(app/'Mirror').chmod(0o755)
        (app/'README.txt').write_text('Mirror 0.1.0 — Linux x86-64 alpha\n\nBuilt on Ubuntu 24.04. Requires glibc 2.39+, Vulkan-capable graphics drivers, X11/XWayland and JACK or PipeWire JACK. Run ./Mirror after extraction to open the normal title screen. Optional ./Mirror --daw-only WebGPU opens the same DAW directly. Zenity supplies Save/Open dialogs. FFmpeg in PATH supplies non-WAV conversion.\n\nPrismals is a separate optional download. Extract its Prismals folder beside this Mirror folder and run Prismals/Launch with Mirror. The helper selects that mod only for its launched process; it does not rewrite your instance settings.\n\nYour projects and user library stay under ~/.local/share/MirrorPrismals, separate from this application. Diagnostics stay under ~/.local/state/MirrorPrismals. No user files are included.\nThe graphical instance launcher/installer, title-screen music, native third-party plug-in hosting, desktop relay services and some platform services are still in development on Linux. This package is not evidence of full platform parity. See included third-party license and source materials.\nSupport: mirrorprismals@gmail.com\n')
        files={str(p.relative_to(app)):hashlib.sha256(p.read_bytes()).hexdigest() for p in app.rglob('*') if p.is_file()}
        assert not any(Path(n).parts[0] in ['USER','Saves'] for n in files)
        (app/'package-manifest.json').write_text(json.dumps({'platform':'Linux-x86_64','version':'0.1.0','files':files},indent=2)+'\n')
        dest=output/'Mirror';backup=output/'.Mirror.previous'
        if backup.exists():raise RuntimeError('Previous package backup requires review')
        if dest.exists():dest.rename(backup)
        try:app.rename(dest)
        except BaseException:
            if backup.exists():backup.rename(dest)
            raise
        if backup.exists():shutil.rmtree(backup)
        print(dest)

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--engine',type=Path,default=Path(os.environ.get('CARGO_TARGET_DIR',ROOT/'target'))/'release/wormwood')
    parser.add_argument('--output',type=Path,default=ROOT/'output/Linux')
    parser.add_argument('--patchelf',type=Path,default=shutil.which('patchelf') or Path.home()/'MirrorTools/patchelf/usr/bin/patchelf')
    args=parser.parse_args();package(args.engine.resolve(),args.output,args.patchelf)
if __name__=='__main__':main()
