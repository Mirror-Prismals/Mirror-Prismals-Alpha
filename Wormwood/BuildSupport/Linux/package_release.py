#!/usr/bin/env python3
"""Package the ordinary Linux product and its separately downloaded Prismals mod."""
from pathlib import Path
import argparse
import hashlib
import gzip
import json
import os
import subprocess
import sys
import tarfile

ROOT = Path(__file__).resolve().parents[2]


def archive(directory, destination):
    """Archive only a built product, with stable ownership and timestamps."""
    epoch = int(os.environ.get('SOURCE_DATE_EPOCH', '0'))
    def normalize(info):
        info.uid = info.gid = 0
        info.uname = info.gname = ''
        info.mtime = epoch
        return info
    temporary = destination.with_suffix(destination.suffix + '.tmp')
    with temporary.open('wb') as raw:
        with gzip.GzipFile(fileobj=raw, filename='', mode='wb', mtime=epoch, compresslevel=6) as compressed:
            with tarfile.open(fileobj=compressed, mode='w') as output:
                output.add(directory, arcname=directory.name, recursive=True, filter=normalize)
    temporary.replace(destination)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, default=ROOT/'output/Linux')
    parser.add_argument('--source-commit', default=os.environ.get('MIRROR_RELEASE_SOURCE_COMMIT'))
    args = parser.parse_args()
    output = args.output.resolve()
    subprocess.run([sys.executable, str(ROOT/'BuildSupport/Linux/package_app.py'),
                    '--output', str(output)], check=True)
    products = [('mirror', output/'Mirror', 'Mirror-linux-x86_64.tar.gz')]
    prismals = output/'Prismals'
    # A fresh package prevents old documentation or libraries surviving an update.
    # Only generated product output is replaced, never an installed user mod.
    import shutil
    if (ROOT.parent/'Prismals/build_package.py').is_file():
        if prismals.exists():
            shutil.rmtree(prismals)
        subprocess.run([sys.executable, str(ROOT.parent/'Prismals/build_package.py'),
                        '--output', str(prismals)], check=True)
        products.append(('prismals', prismals, 'Prismals-linux-x86_64.tar.gz'))
        (prismals/'Launch with Mirror').write_text('''#!/usr/bin/env bash
set -euo pipefail
prismals_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
mirror_launcher="$prismals_dir/../Mirror/Mirror"
if [[ ! -x "$mirror_launcher" ]]; then
  printf '%s\\n' 'Extract the Mirror download and this Prismals folder beside one another first.' >&2
  exit 1
fi
if [[ $# -eq 0 ]]; then set -- --title WebGPU; fi
exec "$mirror_launcher" --mod-dir "$prismals_dir" --mod prismals "$@"
''')
        (prismals/'Launch with Mirror').chmod(0o755)
        (prismals/'INSTALL.txt').write_text(
            'Prismals — optional Mirror expansion, Linux x86-64 alpha\n\n'
            'Extract this Prismals folder beside the Mirror folder from the separate Mirror download. '
            'Run ./Prismals/"Launch with Mirror" to open Mirror with this mod. '
            'Running ./Mirror/Mirror by itself leaves Prismals disabled. '
            'The helper does not install files into your account or change saved mod selections.\n\n'
            'The graphical launcher and automatic mod installation on Linux are still in development.\n')
    records = []
    for product, folder, filename in products:
        provenance = {'product': product, 'platform': 'linux-x86_64',
                      'source_commit': args.source_commit}
        (folder/'release-provenance.json').write_text(json.dumps(provenance, indent=2)+'\n')
        destination = output/filename
        archive(folder, destination)
        digest = hashlib.sha256()
        with destination.open('rb') as source:
            for chunk in iter(lambda: source.read(1024*1024), b''):
                digest.update(chunk)
        records.append({**provenance, 'kind': 'binary', 'filename': filename,
                        'bytes': destination.stat().st_size, 'sha256': digest.hexdigest()})
    (output/'release-artifacts.json').write_text(json.dumps(records, indent=2)+'\n')
    print(json.dumps(records, indent=2))


if __name__ == '__main__':
    main()
