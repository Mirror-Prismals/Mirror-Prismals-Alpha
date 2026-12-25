#!/usr/bin/env python3
"""Build the app used for ordinary local testing at output/macOS/Mirror.app.

Compilation and packaging never launch the application or choose a project/settings
profile. Finder and command-line users open the same signed bundle afterwards.
Local JACK/graphics installations stay external until the explicit public-runtime
packaging step. The LGPL sound-file implementation is always bundled separately.
"""
from pathlib import Path
import argparse,plistlib,shutil,subprocess,json,os,sys,re
import tempfile
from uuid import uuid4
from datetime import datetime, timezone
from license_materials import digest
from mod_trust import record_packages
ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'BuildSupport'))
from package_assets import stage_runtime_assets
DEFAULT_OUTPUT = ROOT / 'output' / 'macOS'
# AUTHOR POLICY: features ship through this canonical build and app, never a
# separate feature preview. Keep the authored built-ins explicit; do not scan
# and silently package arbitrary folders under Mods.
BUILTIN_MOD_PACKAGES = ()
MAX_MOD_MANIFEST_BYTES = 256 * 1024
MAX_EXTRA_MOD_PACKAGES = 64
MICROPHONE_USAGE_DESCRIPTION = 'Mirror uses audio input to record and monitor the inputs you select.'


def valid_mod_id(identifier):
    return (isinstance(identifier, str) and 1 <= len(identifier) <= 64
            and all(c in 'abcdefghijklmnopqrstuvwxyz0123456789-_' for c in identifier))


def read_mod_json(path):
    with path.open('rb') as handle:
        data = handle.read(MAX_MOD_MANIFEST_BYTES + 1)
    if len(data) > MAX_MOD_MANIFEST_BYTES:
        raise ValueError(f'Mod manifest exceeds {MAX_MOD_MANIFEST_BYTES} bytes: {path}')
    value = json.loads(data)
    if not isinstance(value, dict):
        raise ValueError(f'Mod manifest must be an object: {path}')
    return value


def stage_mod_packages(source_root: Path, assets: Path, extra_packages):
    """Package authored built-ins and explicit extras, preserving author selection."""
    if len(extra_packages) > MAX_EXTRA_MOD_PACKAGES:
        raise ValueError('Too many additional mod packages')
    packages = [(source_root / 'Mods' / folder, expected)
                for folder, expected in BUILTIN_MOD_PACKAGES]
    packages.extend((Path(package), None) for package in extra_packages)
    planned = []
    identifiers = set()
    for package, expected in packages:
        manifest = read_mod_json(package / 'mod.json')
        identifier = manifest.get('id')
        if not valid_mod_id(identifier):
            raise ValueError(f'Invalid mod package id: {identifier!r}')
        if manifest.get('schema_version') != 1 or manifest.get('api_version') != 1:
            raise ValueError(f'Unsupported mod manifest/API version: {package}')
        if expected is not None and identifier != expected:
            raise ValueError(f'Expected built-in mod {expected}, found {identifier}')
        if identifier in identifiers:
            raise ValueError(f'Duplicate mod package {identifier}')
        identifiers.add(identifier)
        planned.append((package, identifier))

    selection_path = source_root / 'Mods' / 'enabled.json'
    selection = read_mod_json(selection_path)
    enabled = selection.get('enabled')
    if (selection.get('schema_version') != 1 or not isinstance(enabled, list)
            or len(enabled) > len(planned)
            or not all(valid_mod_id(identifier) for identifier in enabled)
            or len(set(enabled)) != len(enabled)):
        raise ValueError('Invalid authored mod selection')
    missing = set(enabled) - identifiers
    if missing:
        raise ValueError(f'Enabled mod is not packaged: {", ".join(sorted(missing))}')

    destination = assets / 'Mods'
    destination.mkdir(parents=True)
    for package, identifier in planned:
        shutil.copytree(package, destination / identifier,
                        ignore=shutil.ignore_patterns('__pycache__', '*.pyc'))
    # Explicit extra packages remain disabled unless the authored selection
    # already names them. Packaging itself never changes the enabled list.
    shutil.copy2(selection_path, destination / 'enabled.json')

def run(args):subprocess.run([str(a) for a in args],cwd=ROOT,check=True)
def main():
    # App builds and live UI publication share one coordinator across agent tabs.
    import sys
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
    from build_lock import build_lock
    with build_lock(ROOT):
        build_main()


def build_main():
    parser=argparse.ArgumentParser(description=__doc__)
    # Ordinary feature work always uses Build.command and DEFAULT_OUTPUT.
    # The alternate output and engine flags are for explicitly requested
    # diagnostics only, never a fallback for a failed canonical build.
    parser.add_argument('--output-dir',type=Path,default=DEFAULT_OUTPUT,
                        help='App destination (default: output/macOS); custom paths are for explicit diagnostics')
    parser.add_argument("--mod-package",type=Path,action="append",default=[],help="Also package an explicit optional mod; packaging does not enable it")
    parser.add_argument('--engine', type=Path, help='Package this existing engine executable without rebuilding (does not establish release validation)')
    args=parser.parse_args()
    if args.engine is not None:
        args.engine = args.engine.resolve(strict=True)
        if not args.engine.is_file():
            parser.error('--engine must name an existing executable file')
    else:
        run(['cargo','build','--release','--offline','--locked'])
    project = json.loads((ROOT / 'Project.json').read_text())
    output = args.output_dir.resolve()
    output.mkdir(parents=True, exist_ok=True)
    destination = output / f"{project['name']}.app"
    # Work beside the destination so publication uses same-filesystem renames.
    # Failed compiles, asset copies or signatures leave the last usable app intact.
    with tempfile.TemporaryDirectory(prefix='.mirror-build-', dir=output) as staging:
        app = Path(staging) / destination.name
        stage = Path(staging)
        package_app(args, project, app)
        companions = []
        for name, suffix, source in [('Mirror Launcher', 'launcher', 'LauncherEntry.m'),
                                     ('Mirror Installer', 'installer', 'Installer.m')]:
            companion = stage / (name + '.app')
            package_companion(companion, name, project['bundle_id'] + '.' + suffix, source)
            companions.append(companion)
        packages = stage / 'Mirror Mod Packages'
        packages.mkdir()
        run([sys.executable, ROOT/'BuildSupport/build_stock_effects.py', packages])
        prismals = ROOT.parent / 'Prismals'
        # The base-only source archive deliberately contains no Prismals tree.
        if (prismals/'build_package.py').is_file():
            run([sys.executable, prismals/'build_package.py', '--output', packages/'prismals'])
        # Seal the official outputs before staging any user-supplied extras.
        record_packages(app, packages)
        run(['codesign','--force','--sign','-',app])
        run(['codesign','--verify','--deep','--strict',app])
        verify_launch(app)
        for extra in args.mod_package:
            manifest = read_mod_json(extra / 'mod.json')
            if manifest.get('schema_version') != 1 or manifest.get('api_version') != 1 or not valid_mod_id(manifest.get('id')):
                raise ValueError(f'Invalid optional mod package: {extra}')
            shutil.copytree(extra, packages/manifest['id'])
        # All binaries and packages exist before the first product is published.
        publish_products([app, *companions, packages], output)
    print(f"Built {destination}\nOpen this app to test. The build does not launch it.")


def package_companion(app: Path, name: str, identifier: str, source: str):
    contents = app / 'Contents'
    mac = contents / 'MacOS'
    mac.mkdir(parents=True)
    (contents / 'Resources').mkdir()
    shutil.copy2(ROOT/'Art/AppIcon/Ruby.icns', contents/'Resources/Ruby.icns')
    info = {'CFBundleExecutable': 'MirrorCompanion', 'CFBundleIdentifier': identifier,
            'CFBundleDisplayName': name, 'CFBundleName': name, 'CFBundlePackageType': 'APPL',
            'CFBundleVersion': '1', 'CFBundleShortVersionString': '0.1.0',
            'CFBundleIconFile': 'Ruby.icns', 'LSMinimumSystemVersion': '13.0',
            'NSHighResolutionCapable': True, 'LSUIElement': name == 'Mirror Launcher'}
    if source == 'LauncherEntry.m':
        # The launcher remains responsible for its game subprocesses in TCC.
        # A description on Mirror.app alone does not cover this launch path.
        info['NSMicrophoneUsageDescription'] = MICROPHONE_USAGE_DESCRIPTION
        info['NSAudioCaptureUsageDescription'] = 'Record desktop audio into a track when you select Desktop Audio.'
    (contents/'Info.plist').write_bytes(plistlib.dumps(info))
    if source == 'LauncherEntry.m':
        verify_microphone_usage(app)
    run(['xcrun','clang','-mmacosx-version-min=13.0','-fobjc-arc','-Wno-deprecated-declarations',
         '-framework','Cocoa','-framework','OpenGL','-framework','Metal',
         ROOT/'BuildSupport/macOS'/source, '-o', mac/'MirrorCompanion'])
    run(['codesign','--force','--sign','-',app])
    run(['codesign','--verify','--deep','--strict',app])


def publish_products(staged, output):
    backups, published = {}, []
    try:
        for item in staged:
            destination = output/item.name
            if destination.exists():
                backup = output/f'.{item.name}.previous-{uuid4().hex}'
                destination.rename(backup)
                backups[destination] = backup
            item.rename(destination)
            published.append((destination,item))
    except BaseException:
        for destination,item in reversed(published):
            destination.rename(item)
        for destination,backup in backups.items():
            backup.rename(destination)
        raise
    for backup in backups.values():
        shutil.rmtree(backup, ignore_errors=True)


def publish_app(staged: Path, destination: Path):
    """Replace a verified bundle, restoring the previous one if publication fails."""
    # Keep recovery outside the temporary staging directory: if the OS also
    # rejects rollback, TemporaryDirectory cleanup must not erase the old app.
    previous = destination.with_name(f'.{destination.name}.previous-{uuid4().hex}')
    had_previous = destination.exists()
    if had_previous:
        destination.rename(previous)
    try:
        staged.rename(destination)
    except BaseException:
        if had_previous:
            try:
                previous.rename(destination)
            except OSError as error:
                raise RuntimeError(f'Could not restore the previous app; it remains at {previous}') from error
        raise
    if had_previous:
        shutil.rmtree(previous, ignore_errors=True)


def build_info(engine: Path, reused: bool):
    def git(*args):
        result = subprocess.run(['git', *args], cwd=ROOT, capture_output=True, text=True)
        return result.stdout.strip() if result.returncode == 0 else None

    status = git('status', '--porcelain', '--untracked-files=no')
    engine_hash = digest(engine)
    return {
        'schema_version': 1,
        'built_at_utc': datetime.now(timezone.utc).isoformat(),
        'source_revision': git('rev-parse', 'HEAD'),
        'tracked_source_dirty': None if status is None else bool(status),
        'engine_reused': reused,
        'engine_sha256': engine_hash,
    }



def verify_microphone_usage(app: Path):
    with (app / 'Contents' / 'Info.plist').open('rb') as handle:
        description = plistlib.load(handle).get('NSMicrophoneUsageDescription')
    if not isinstance(description, str) or not description.strip():
        raise ValueError(f'{app.name} is missing its microphone usage description')


def verify_launch(app: Path):
    """Inspect the signed Finder entry without creating a window or audio session."""
    verify_microphone_usage(app)
    contents = app / 'Contents'
    engine = contents / 'MacOS' / 'wormwood-engine'
    completed = subprocess.run(
        [str(contents / 'MacOS' / 'Wormwood'), '--inspect-launch'],
        check=True, capture_output=True, text=True, timeout=15,
    )
    report = json.loads(completed.stdout)
    metadata = json.loads((contents / 'Resources' / 'build-info.json').read_text())
    expected_arguments = ['--new-session', 'WebGPU']
    if report.get('arguments') != expected_arguments:
        raise ValueError('Finder launch must open a fresh theatre DAW session through WebGPU')
    if report.get('engine') != str(engine):
        raise ValueError('Finder launch references another engine executable')
    asset_root = str(contents / 'Resources' / 'EngineAssets')
    if report.get('configuration', {}).get('WORMWOOD_ASSET_ROOT') != asset_root:
        raise ValueError('Finder launch references another asset directory')
    if report.get('build') != metadata or metadata.get('engine_sha256') != digest(engine):
        raise ValueError('Finder launch build identity does not match its signed engine')
    # Parse the exact bundled contracts through the engine before publishing.
    # This inspection starts no Systems, window, audio session or user project.
    environment = os.environ.copy()
    environment['WORMWOOD_ASSET_ROOT'] = asset_root
    environment['MIRROR_MODS'] = ''
    environment.pop('MIRROR_MOD_PATH', None)
    environment.pop('MIRROR_INSTANCE_ID', None)
    inspected = subprocess.run(
        [str(engine), '--inspect-intent', '--json'], cwd=asset_root,
        env=environment, capture_output=True, text=True, timeout=30,
    )
    if inspected.returncode:
        raise ValueError(f'Bundled startup contracts are invalid: {inspected.stderr.strip()}')
    json.loads(inspected.stdout)


def package_app(args, project, app: Path):
    contents = app / 'Contents'
    mac = contents / 'MacOS'
    assets = contents / 'Resources' / 'EngineAssets'
    mac.mkdir(parents=True)
    assets.mkdir(parents=True)
    target=Path(os.environ.get('CARGO_TARGET_DIR','target'))
    if not target.is_absolute():target=ROOT/target
    shutil.copy2(args.engine if args.engine is not None else target/'release/wormwood',mac/'wormwood-engine')
    # Preserve LGPL replaceability in the ordinary product, not only a special
    # release wrapper. Never silently ship the old statically embedded copy.
    load_commands = subprocess.check_output(['otool','-l',str(mac/'wormwood-engine')],text=True)
    rpaths = re.findall(r'cmd LC_RPATH\s+cmdsize \d+\s+path (.*?) \(offset',load_commands)
    candidates = [Path(p)/'libmirror_sndfile.dylib' for p in rpaths if p.startswith('/')]
    source = next((p for p in candidates if p.is_file()),None)
    if source is None:
        raise ValueError('Engine lacks the replaceable macOS sound-file runtime; rebuild it normally')
    frameworks=contents/'Frameworks';frameworks.mkdir()
    soundfile=frameworks/'libmirror_sndfile.dylib';shutil.copy2(source,soundfile)
    run(['codesign','--force','--sign','-',soundfile])
    for path in rpaths:
        if path.startswith('/'):
            run(['install_name_tool','-delete_rpath',path,mac/'wormwood-engine'])
    # Sign the large engine before staging the asset banks. codesign may
    # need a temporary copy, and nothing below changes the engine executable.
    run(['codesign','--force','--sign','-',mac/'wormwood-engine'])
    materials=contents/'Resources/RuntimeSources/libsndfile';materials.mkdir(parents=True)
    for name in ['util_sndfile.c','util_sndfile.h','chuck_def.h']:
        shutil.copy2(ROOT/'Audio/native/chuck'/name,materials/name)
    for name in ['LGPL-2.1.txt','GSM-COPYRIGHT.txt','libsndfile-NOTICE.txt']:
        shutil.copy2(ROOT/'BuildSupport/Licenses'/name,materials/name)
    shutil.copy2(ROOT/'Audio/native/CHUCK-LICENSE.MIT',materials/'CHUCK-LICENSE.MIT')
    (materials/'BUILD.txt').write_text('''This is the exact sound-file implementation used by this Mac package.
Build a replacement using Xcode Command Line Tools:
clang -dynamiclib -O3 -arch arm64 -mmacosx-version-min=13.0 -I. util_sndfile.c -install_name @rpath/libmirror_sndfile.dylib -o libmirror_sndfile.dylib
Copy the library into a copy of Mirror.app/Contents/Frameworks, then ad-hoc sign:
codesign --force --sign - Mirror.app/Contents/Frameworks/libmirror_sndfile.dylib
codesign --force --sign - Mirror.app
The engine uses disabled library validation to permit compatible replacements.
You may modify these LGPL components and reverse engineer Mirror as necessary
to debug those modifications. Mirror's proprietary terms do not restrict those rights.
''')
    # Network/cryptography companion stays outside the real-time engine. It is
    # dormant unless MIRROR_SYNC_RELAY explicitly enables a supported service.
    cache=args.output_dir.resolve()/'swift-module-cache';cache.mkdir(exist_ok=True)
    opus_object=cache/'OpusShim.o'
    run(['xcrun','clang','-O2','-Wall','-Wextra','-Werror','-mmacosx-version-min=13.0','-c','BuildSupport/session-host/OpusShim.c','-o',opus_object])
    run(['xcrun','swiftc','-O','-parse-as-library','-target',f'{os.uname().machine}-apple-macosx13.0','-module-cache-path',cache,'BuildSupport/session-host/RelayHost.swift','BuildSupport/session-host/OpusCodec.swift',opus_object,'-o',mac/'mirror-sync-host'])
    stage_runtime_assets(ROOT, assets)
    if os.environ.get('MIRROR_VST2_ENGINE') == 'rust':
        # Opt-in builds use the same app and asset layout as ordinary builds.
        worker_path = Path('build/vst2-compat/mirror-vst2-worker-macos')
        worker = assets / worker_path
        if not (ROOT / worker_path).is_file():
            raise ValueError('Build the Mac Rust VST2 worker with BuildSupport/build_vst2_worker_macos.sh first')
        worker.parent.mkdir(parents=True)
        shutil.copy2(ROOT / worker_path, worker)
        run(['codesign', '--force', '--sign', '-', worker])
    info={'CFBundleExecutable':'Wormwood','CFBundleIdentifier':project['bundle_id'],'CFBundleName':project['name'],'CFBundleDisplayName':project['display_name'],'WormwoodDataDirectory':project['data_directory'],'DefaultScene':project['default_scene'],'EnvironmentLabel':project['environment_label'],'EnvironmentControls':project['environment_controls'],'CFBundlePackageType':'APPL','CFBundleShortVersionString':'0.1.0','CFBundleVersion':'1','LSMinimumSystemVersion':'13.0','NSHighResolutionCapable':True,'NSPrincipalClass':'NSApplication'}
    shutil.copy2(ROOT/'Art/AppIcon/Ruby.icns',contents/'Resources/Ruby.icns')
    info['CFBundleIconFile']='Ruby.icns'
    # The engine promotes itself when it opens a window. Keep Finder startup quiet.
    info['LSUIElement']=True
    info['NSMicrophoneUsageDescription']=MICROPHONE_USAGE_DESCRIPTION
    info['NSAudioCaptureUsageDescription']='Record desktop audio into a track when you select Desktop Audio.'
    (contents/'Info.plist').write_bytes(plistlib.dumps(info))
    run(['xcrun','clang','-mmacosx-version-min=13.0','-fobjc-arc','-framework','Cocoa',ROOT/'BuildSupport/macOS/GameEntry.m','-o',mac/'Wormwood'])
    # Store build identity inside the signature so a copied bundle remains identifiable.
    metadata = build_info(mac / 'wormwood-engine', args.engine is not None)
    (contents / 'Resources' / 'build-info.json').write_text(json.dumps(metadata, indent=2) + '\n')
if __name__=='__main__':main()
