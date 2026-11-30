#!/usr/bin/env python3
"""Exercise the real dylib ABI and frame-boundary host without opening Mirror."""
from pathlib import Path
import os
import subprocess
import tempfile
from ui_reload import ROOT, SOURCES, snapshot, contract, atomic_json


def main():
    dependencies = ROOT / 'target/debug/deps'
    externs = []
    for name in ('libloading', 'serde_json'):
        candidates = sorted(dependencies.glob(f'lib{name}-*.rlib'), key=lambda p: p.stat().st_mtime, reverse=True)
        if not candidates:
            raise RuntimeError(f'Missing cached {name}; run the regular build first')
        externs.extend(['--extern', f'{name}={candidates[0]}'])
    with tempfile.TemporaryDirectory(prefix='wormwood-ui-check-') as temporary:
        directory = Path(temporary)
        original = snapshot()
        for index, name in enumerate(('baseline', 'changed', 'invalid', 'late_failure')):
            fixture = directory / name
            fixture.mkdir()
            source = dict(original)
            if name == 'changed':
                before = b'SIDE_FRACTION: f64 = 0.2;'
                assert before in source['PanelLayoutCore.rs']
                source['PanelLayoutCore.rs'] = source['PanelLayoutCore.rs'].replace(before, b'SIDE_FRACTION: f64 = 0.24;')
            elif name == 'invalid':
                source['ReloadModule.rs'] = source['ReloadModule.rs'].replace(b'reply.write(value)', b'reply.write(reload_protocol::Reply{rects:[[f64::NAN;4];4]})')
            elif name == 'late_failure':
                needle = b'match std::panic::catch_unwind'
                source['ReloadModule.rs'] = source['ReloadModule.rs'].replace(needle, b'if unsafe{(*request).viewport[0]}>2500. {return 3;}\n    '+needle)
            for filename, data in source.items():
                (fixture / filename).write_bytes(data)
            generation = chr(ord('a') + index) * 64
            library = f'ui-{generation}.dylib'
            subprocess.run(['rustc', '--edition=2024', '--crate-type=cdylib', '-A', 'unused_variables',
                            str(fixture / 'ReloadModule.rs'), '-o', str(fixture / library)], check=True)
            subprocess.run(['codesign', '--force', '--sign', '-', str(fixture / library)], check=True, capture_output=True)
            atomic_json(fixture / 'current.json', {'schema': 1, 'generation': generation,
                        'library': library, 'contract': contract(source['ReloadProtocol.rs'])})
        executable = directory / 'reload-tests'
        env = dict(os.environ, CARGO_MANIFEST_DIR=str(ROOT), WORMWOOD_UI_TEST_FIXTURES=str(directory))
        subprocess.run(['rustc', '--edition=2024', '--test', str(ROOT / 'Workstation/ReloadTests.rs'),
                        '-L', f'dependency={dependencies}', *externs, '-o', str(executable)], env=env, check=True)
        subprocess.run([str(executable), '--test-threads=1', '--include-ignored'], env=env, check=True)

if __name__ == '__main__':
    main()
