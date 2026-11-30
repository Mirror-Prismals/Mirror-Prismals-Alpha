#!/usr/bin/env python3
"""Verify and atomically activate an immutable sync preview, never the public root."""
from pathlib import Path, PurePosixPath
import argparse, hashlib, json, os, re, shutil, tarfile, tempfile


def digest(path):
    result = hashlib.sha256()
    with path.open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            result.update(block)
    return result.hexdigest()


def relative(name):
    path = PurePosixPath(name)
    if (not isinstance(name, str) or not name or path.is_absolute()
            or any(part in ('', '.', '..') for part in name.split('/')) or '\\' in name):
        raise ValueError('Invalid release path')
    return path


def activate(manifest_path, delta_path, public, state):
    manifest = json.loads(manifest_path.read_text())
    base_id, release_id = manifest['base_release'], manifest['preview_release']
    for value in (base_id, release_id):
        if not isinstance(value, str) or not re.fullmatch('[a-f0-9]{20}', value):
            raise ValueError('Invalid release ID')
    files, changed = manifest['files'], manifest['changed']
    if (not isinstance(files, dict) or len(files) > 3000 or not isinstance(changed, list)
            or len(set(changed)) != len(changed) or not set(changed).issubset(files)):
        raise ValueError('Invalid manifest')
    for name, checksum in files.items():
        relative(name)
        if not isinstance(checksum, str) or not re.fullmatch('[a-f0-9]{64}', checksum):
            raise ValueError('Invalid file hash')
    base = public / 'releases' / base_id
    destination = public / 'releases' / release_id
    if not base.is_dir() or base.is_symlink() or destination.exists():
        raise ValueError('Missing base release or destination already exists')
    root_hash = digest(public / 'index.html')
    with tempfile.TemporaryDirectory(prefix='sync-release-', dir=state) as temporary:
        staging = Path(temporary)
        with tarfile.open(delta_path) as archive:
            members = archive.getmembers()
            expected = set(changed) | {'preview-index.html'}
            if (len(members) != len(expected) or {item.name for item in members} != expected
                    or any(not item.isfile() or item.size > 1024 ** 3 for item in members)
                    or sum(item.size for item in members) > 2 * 1024 ** 3):
                raise ValueError('Unexpected archive member')
            for member in members:
                name = relative(member.name)
                target = staging / name
                target.parent.mkdir(parents=True, exist_ok=True)
                with archive.extractfile(member) as source, target.open('xb') as sink:
                    shutil.copyfileobj(source, sink)
        for name in changed:
            if digest(staging / name) != files[name]:
                raise ValueError('Changed file hash mismatch: ' + name)
        entry = (staging / 'preview-index.html').read_bytes()
        if ('<base href="/releases/' + release_id + '/">').encode() not in entry:
            raise ValueError('Preview entry points at a different release')
        def link(source, target):
            if Path(source).is_symlink():
                raise ValueError('Symlinks are not release files')
            return os.link(source, target)
        shutil.copytree(base, destination, copy_function=link)
        try:
            # Unlink first: writing an old hard link would mutate the live base.
            for name in changed:
                target = destination / name
                if target.exists():
                    target.unlink()
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(staging / name, target)
                target.chmod(0o644)
            for file in destination.rglob('*'):
                if file.is_file() and file.relative_to(destination).as_posix() not in files:
                    file.unlink()
            for name, checksum in files.items():
                path = destination / name
                if path.is_symlink() or not path.is_file() or digest(path) != checksum:
                    raise ValueError('Release verification failed: ' + name)
        except Exception:
            shutil.rmtree(destination)
            raise
        entry_path = public / 'sync-preview/index.html'
        backup = state / ('preview-index-before-' + release_id + '.html')
        shutil.copyfile(entry_path, backup)
        temporary_entry = entry_path.with_suffix('.new')
        temporary_entry.write_bytes(entry)
        temporary_entry.chmod(0o644)
        temporary_entry.replace(entry_path)
        if digest(public / 'index.html') != root_hash:
            shutil.copyfile(backup, entry_path)
            raise ValueError('Public root changed during activation')
        manifest['previous_preview'] = base_id
        manifest['public_root_sha256'] = root_hash
        (state / 'web-preview-manifest.json').write_text(json.dumps(manifest, indent=2) + '\n')
    return {'preview_release': release_id, 'verified_files': len(files), 'public_root_unchanged': True}


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('manifest', type=Path)
    parser.add_argument('delta', type=Path)
    parser.add_argument('--public', type=Path, default=Path('/var/www/mirror'))
    parser.add_argument('--state', type=Path, default=Path('/opt/mirror/sync-pilot'))
    args = parser.parse_args()
    print(json.dumps(activate(args.manifest, args.delta, args.public, args.state)))
