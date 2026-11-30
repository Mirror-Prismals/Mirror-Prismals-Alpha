#!/usr/bin/env python3
"""Build/reload panel geometry inside the canonical Mirror app. Never launches it."""
# AGENTS: Do not run build/watch or activate hot reloading unless the user
# explicitly asks to use it. Ordinary development uses ./Build.command.
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
from build_lock import build_lock

ROOT = Path(__file__).resolve().parents[1]
DIRECTORY = ROOT / 'output' / 'hot-reload'
SOURCES = ('PanelLayoutCore.rs', 'PanelMotion.rs', 'ReloadProtocol.rs', 'ReloadModule.rs')

def snapshot():
    return {name: (ROOT / 'Workstation' / name).read_bytes() for name in SOURCES}

def identity(sources):
    digest = hashlib.sha256()
    for name, data in sorted(sources.items()):
        digest.update(name.encode() + b'\0' + data + b'\0')
    digest.update(subprocess.check_output(['rustc', '-vV']))
    return digest.hexdigest()

def contract(data):
    value = 14695981039346656037
    for byte in data:
        value = ((value ^ byte) * 1099511628211) & ((1 << 64) - 1)
    return f'{value:016x}'

def atomic_json(path, value):
    temporary = path.with_suffix('.tmp')
    temporary.write_text(json.dumps(value, indent=2) + '\n')
    os.replace(temporary, path)

def read_json(path):
    try:
        return json.loads(path.read_text())
    except (OSError, ValueError):
        return {}

def build(force=False):
    with build_lock(ROOT):
        try:
            for attempt in range(3):
                sources = snapshot()
                generation = identity(sources)
                current = read_json(DIRECTORY / 'current.json')
                if not force and current.get('generation') == generation and (DIRECTORY / current.get('library', '')).is_file():
                    print(f'UI {generation[:8]} already published.', flush=True)
                    return generation
                atomic_json(DIRECTORY / 'build-status.json', {'state': 'building', 'generation': generation})
                # Compile a coherent snapshot. rustc never reads actively edited
                # source, and publication rechecks it after compilation.
                with tempfile.TemporaryDirectory(prefix='.build-', dir=DIRECTORY) as temporary:
                    directory = Path(temporary)
                    for name, data in sources.items():
                        (directory / name).write_bytes(data)
                    library = f'ui-{generation}.dylib'
                    subprocess.run(['rustc', '--edition=2024', '--crate-type=cdylib',
                                    '--crate-name=wormwood_ui', '-C', 'opt-level=2',
                                    str(directory / 'ReloadModule.rs'), '-o', str(directory / library)], check=True)
                    subprocess.run(['codesign', '--force', '--sign', '-', str(directory / library)], check=True, capture_output=True)
                    if snapshot() != sources:
                        print('UI source changed during build; discarding stale result.', flush=True)
                        continue
                    os.replace(directory / library, DIRECTORY / library)
                manifest = {'schema': 1, 'generation': generation, 'library': library,
                            'contract': contract(sources['ReloadProtocol.rs'])}
                atomic_json(DIRECTORY / 'current.json', manifest)
                atomic_json(DIRECTORY / 'build-status.json', {'state': 'published', **manifest})
                # Only our immutable generated module files are pruned. User
                # sources, projects, existing apps and old test trees are untouched.
                history = sorted(DIRECTORY.glob('ui-*.dylib'), key=lambda p: p.stat().st_mtime, reverse=True)
                for old in history[3:]:
                    if old.name != library:
                        old.unlink(missing_ok=True)
                print(f'Published UI {generation[:8]}. The open Mirror app will check it at a frame boundary.', flush=True)
                return generation
            raise RuntimeError('UI sources kept changing; no stale module was published. Retry after edits settle.')
        except Exception as error:
            atomic_json(DIRECTORY / 'build-status.json', {'state': 'failed', 'error': str(error)})
            raise

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('command', choices=('build', 'watch', 'status', 'disable'), nargs='?', default='build')
    parser.add_argument('--force', action='store_true', help='Rebuild even if the current source is already published')
    args = parser.parse_args()
    if args.command == 'status':
        print(json.dumps({name: read_json(DIRECTORY / f'{name}.json') for name in ('build-status', 'runtime-status', 'current')}, indent=2))
        return
    if args.command == 'disable':
        with build_lock(ROOT):
            (DIRECTORY / 'current.json').unlink(missing_ok=True)
            atomic_json(DIRECTORY / 'build-status.json', {'state': 'disabled'})
        print('Requested built-in UI. The open app switches at its next frame boundary.')
        return
    if args.command == 'build':
        build(args.force)
        return
    print('Watching panel layout. Other engine changes still require ./Build.command. Ctrl-C stops watching.', flush=True)
    previous = None
    try:
        while True:
            current = snapshot()
            if current != previous:
                time.sleep(0.35)
                if snapshot() != current:
                    continue
                try:
                    build(args.force)
                except Exception as error:
                    print(f'UI build failed; keeping the previous module: {error}', file=sys.stderr, flush=True)
                previous = current
            time.sleep(0.35)
    except KeyboardInterrupt:
        pass

if __name__ == '__main__':
    try:
        main()
    except (OSError, RuntimeError, subprocess.CalledProcessError) as error:
        print(f'UI reload: {error}', file=sys.stderr)
        sys.exit(1)
