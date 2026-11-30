#!/usr/bin/env python3
"""Audit an existing app to a separate folder without changing the signed app.

Requires its original runtime-manifest.json and the installed source runtimes.
The resulting receipts/notices are evidence, not corresponding-source delivery.
"""
import argparse
import json
from pathlib import Path

from license_materials import stage_engine_licenses, stage_runtime_licenses


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('app', type=Path)
    parser.add_argument('--manifest', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    app = args.app.resolve(strict=True)
    output = args.output.resolve()
    if output == app or app in output.parents:
        parser.error('Audit output must be outside the inspected app')
    if output.exists():
        parser.error('Use a new output directory to avoid mixing audit runs')
    entries = json.loads(args.manifest.read_text())
    mapping = {}
    for entry in entries:
        source = Path(entry['source']).resolve(strict=True)
        bundled = (app / entry['bundled']).resolve(strict=True)
        if app not in bundled.parents:
            parser.error('Bundled path escaped the inspected app')
        mapping[source] = bundled
    stage_runtime_licenses(mapping, app, output_dir=output / 'RuntimeLicenses',
                          hash_stage='inspected app; hashes are not assumed equal to pre-signing manifest')
    stage_engine_licenses(Path(__file__).resolve().parents[2], output)
    print(f'Audited {len(mapping)} runtime binaries. Evidence: {output}')
    print('No app files changed. Release licensing review remains required.')


if __name__ == '__main__':
    main()
