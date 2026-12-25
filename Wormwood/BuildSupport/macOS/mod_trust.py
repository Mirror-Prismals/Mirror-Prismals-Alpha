"""Record only the packages produced by the stock and Prismals build steps."""
import json
from pathlib import Path
from license_materials import digest

OFFICIAL_IDS = frozenset({
    'real-summer', 'in-the-box', 'starried', 'hyacinth', 'color-distortion',
    'vinyl-sim', 'real-tape', 'prismals',
})
RESOURCE = 'Contents/Resources/official-mods.json'


def package_files(root: Path, identifier: str):
    if identifier not in OFFICIAL_IDS or root.is_symlink() or not root.is_dir():
        raise ValueError(f'Unexpected official package {identifier}')
    files = {}
    for path in sorted(root.rglob('*')):
        if path.is_symlink() or not (path.is_dir() or path.is_file()):
            raise ValueError(f'Invalid package entry {path}')
        if path.is_file() and path.name != '.DS_Store':
            files[path.relative_to(root).as_posix()] = [path.stat().st_size, digest(path)]
    if 'mod.json' not in files or json.loads((root/'mod.json').read_bytes())['id'] != identifier:
        raise ValueError(f'Package identity does not match {identifier}')
    return files


def record_packages(app: Path, directory: Path):
    packages = {p.name: package_files(p, p.name) for p in sorted(directory.iterdir())
                if p.name != '.DS_Store'}
    (app/RESOURCE).write_text(json.dumps(packages, sort_keys=True) + '\n')


def check_prismals_source(app: Path, package: Path):
    expected = json.loads((app/RESOURCE).read_bytes()).get('prismals')
    if package_files(package, 'prismals') != expected:
        raise ValueError('Prismals differs from the Mirror build. Rebuild before signing.')


def record_release_prismals(app: Path, package: Path):
    # The distribution process removes source and signs the separate dylib.
    path = app/RESOURCE
    packages = json.loads(path.read_bytes())
    if 'prismals' not in packages:
        raise ValueError('Build Mirror with Prismals before packaging the release')
    packages['prismals'] = package_files(package, 'prismals')
    path.write_text(json.dumps(packages, sort_keys=True) + '\n')
