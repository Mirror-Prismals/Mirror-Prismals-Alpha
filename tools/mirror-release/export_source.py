#!/usr/bin/env python3
"""Create the official source tree and split source ZIPs from a pinned commit.

`stage --workspace ... --output ...` copies only product source/authoring assets.
`archives --repository ... --commit ... --tag ... --output ...` reads the exact
committed file inventory and verifies materialized Git LFS objects before ZIPs.
No credentials, local Git history, player data or generated app builds are copied.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import subprocess
import tempfile
import zipfile

REPOSITORY = "Mirror-Prismals/Mirror-Prismals-Alpha"
SKIP_DIRS = {".git", ".codex", ".agents", ".aws", ".ssh", "target", "output",
             "node_modules", "__pycache__", ".pytest_cache", ".mypy_cache",
             ".mirror-history", "USER", "Saves", "Diagnostics", "Instances"}
SKIP_SUFFIXES = {".pyc", ".pyo", ".blend1", ".blend2", ".log", ".tmp",
                 ".sqlite", ".sqlite3", ".db", ".wormwood", ".p12", ".pfx",
                 ".pem", ".key", ".p8", ".mobileprovision", ".exe", ".dll",
                 ".dylib", ".so", ".a", ".lib", ".exp", ".pch", ".o"}
LFS_SUFFIXES = {".blend", ".png", ".jpg", ".jpeg", ".webp", ".gif", ".glb",
                ".gltf", ".rgba", ".rgba8", ".rgba32f", ".bin", ".f32le",
                ".wav", ".flac", ".mp3", ".opus", ".aiff", ".exr", ".mp4",
                ".ttf", ".otf", ".icns", ".ico"}
NOTICE_RE = re.compile(r"(?:license|licence|notice|copyright|copying|authors|ofl|unlicense)", re.I)
PRIVATE_RE = re.compile(rb"-----BEGIN (?:RSA |EC |OPENSSH |DSA )?PRIVATE KEY-----|"
                        rb"\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,}|"
                        rb"sk_(?:live|test)_[A-Za-z0-9]{16,}|AKIA[A-Z0-9]{16})\b")


def digest(path: Path) -> str:
    value = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            value.update(block)
    return value.hexdigest()


def selected(relative: PurePosixPath) -> bool:
    if any(p in SKIP_DIRS or p.endswith((".app", ".vst3", ".component")) for p in relative.parts):
        return False
    if len(relative.parts) > 1 and relative.parts[0] == "Wormwood" and relative.parts[1] == "build":
        return False
    name = relative.name
    if (name.startswith(".") and name != ".cargo") or name in {"AGENTS.md", "SOURCE_BACKUP.md", "FORK_BASELINE.json"}:
        return False
    if "design" in name.lower() and relative.suffix.lower() in {".md", ".txt"}:
        return False
    if name.lower().startswith("readme"):
        return False
    if len(relative.parts) == 2 and name.lower().startswith(("license", "copying")):
        return False  # No new product-wide grant. Upstream notices remain below.
    if relative.suffix.lower() in {".md", ".rst"} and not NOTICE_RE.search(name):
        return False
    if relative.suffix.lower() in SKIP_SUFFIXES or name.startswith((".env", "id_rsa", "id_ed25519")):
        return False
    return True


def copy_tree(source: Path, output: Path, prefix: str) -> list[dict]:
    result = []
    for directory, dirs, names in os.walk(source, followlinks=False):
        local = Path(directory)
        dirs[:] = sorted(d for d in dirs if selected(PurePosixPath(prefix, *(local / d).relative_to(source).parts)))
        for name in sorted(names):
            path = local / name
            relative = PurePosixPath(prefix, *path.relative_to(source).parts)
            if not selected(relative):
                continue
            if path.is_symlink():
                raise ValueError(f"Symlink requires explicit source review: {relative}")
            target = output / str(relative)
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(path, target)
            target.chmod(0o755 if path.stat().st_mode & 0o111 else 0o644)
            result.append({"path": str(relative), "bytes": target.stat().st_size,
                           "sha256": digest(target)})
    return result


def write_json(path: Path, value: object) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")


def audit(paths: list[Path], root: Path) -> dict:
    problems = []
    lfs = []
    byte_count = 0
    absolute_asset_paths = []
    for path in paths:
        size = path.stat().st_size
        byte_count += size
        relative = path.relative_to(root).as_posix()
        if path.suffix.lower() in LFS_SUFFIXES or size > 50 * 1024 * 1024:
            lfs.append({"path": relative, "bytes": size, "sha256": digest(path)})
        with path.open("rb") as stream:
            # Scan in bounded chunks with overlap so signatures at boundaries count.
            tail = b""
            while block := stream.read(1024 * 1024):
                data = tail + block
                # Raw baked pixels are large. Search C-speed fixed prefixes
                # before applying token-boundary validation to a candidate.
                if any(token in data for token in (b"PRIVATE KEY", b"ghp_", b"gho_", b"ghu_", b"ghs_", b"ghr_", b"github_pat_", b"sk_live_", b"sk_test_", b"AKIA")) and PRIVATE_RE.search(data):
                    problems.append(relative)
                    break
                tail = data[-200:]
        if path.suffix == ".blend":
            # Record metadata risk without printing any embedded filenames/data.
            data = path.read_bytes()
            if b"/Users/" in data or b"C:\\Users\\" in data or b"/home/" in data:
                absolute_asset_paths.append(relative)
    if problems:
        raise ValueError("Credential-shaped content requires review in: " + ", ".join(problems))
    return {"files": len(paths), "bytes": byte_count, "lfs_files": lfs,
            "lfs_bytes": sum(row["bytes"] for row in lfs),
            "blend_files_with_absolute_metadata": absolute_asset_paths,
            "credential_signature_matches": 0,
            "scan_scope": "Known private-key/token signatures; not a guarantee that all content is public-safe."}


def stage(workspace: Path, output: Path) -> dict:
    if output.exists():
        raise ValueError(f"Refusing to merge with an existing staged source tree: {output}")
    output.mkdir(parents=True)
    records = []
    for folder in ("Wormwood", "Prismals"):
        records += copy_tree(workspace / folder, output, folder)
    records += copy_tree(workspace / "tools/mirror-release", output, "tools/mirror-release")
    policy = workspace / "Wormwood/SECURITY.md"
    if policy.is_symlink() or not policy.is_file():
        raise ValueError("Missing regular Wormwood/SECURITY.md for the release")
    dest = output / "SECURITY.md"
    shutil.copyfile(policy, dest)
    records.append({"path": "SECURITY.md", "bytes": dest.stat().st_size, "sha256": digest(dest)})
    workflow = workspace / "tools/mirror-release/source-release.yml"
    if workflow.exists():
        dest = output / ".github/workflows/source-release.yml"
        dest.parent.mkdir(parents=True)
        shutil.copyfile(workflow, dest)
    attributes = "# Materialized assets are required for source ZIPs; GitHub's default ZIP can contain LFS pointers.\n"
    attributes += "".join(f"*{suffix} filter=lfs diff=lfs merge=lfs -text\n" for suffix in sorted(LFS_SUFFIXES))
    # Cover any unusually large assets even if a new extension has been introduced.
    for row in records:
        if row["bytes"] > 50 * 1024 * 1024 and Path(row["path"]).suffix.lower() not in LFS_SUFFIXES:
            attributes += row["path"].replace(" ", "[[:space:]]") + " filter=lfs diff=lfs merge=lfs -text\n"
    (output / ".gitattributes").write_text(attributes)
    (output / ".gitignore").write_text("target/\noutput/\nnode_modules/\n__pycache__/\n.DS_Store\n*.blend1\n.env*\n")
    write_json(output / "release-source.json", {
        "schema_version": 1, "repository": REPOSITORY,
        "products": {"mirror": {"source_directory": "Wormwood",
                                  "standalone_manifest": "Wormwood/Cargo.standalone.toml",
                                  "standalone_lock": "Wormwood/Cargo.standalone.lock"},
                     "prismals": {"source_directory": "Prismals",
                                    "standalone_manifest": "Prismals/Cargo.standalone.toml",
                                    "standalone_lock": "Prismals/Cargo.standalone.lock",
                                    "shared_interface": "Wormwood/Modding/API"}},
        "first_party_license_grant": None,
        "source_archive_command": "python3 tools/mirror-release/export_source.py archives --repository . --commit HEAD --tag TAG --output output/source",
        "generated_binaries_are_release_assets": True,
        "mirror_standalone_does_not_bundle_prismals_ios": True})
    paths = [p for p in output.rglob("*") if p.is_file()]
    report = audit(paths, output)
    write_json(output.parent / "source-stage-audit.json", report)
    write_json(output / "source-snapshot.json", {
        "schema_version": 1, "repository": REPOSITORY,
        "files": sorted(records, key=lambda row: row["path"]),
        "excluded": ["Git history", "player files", "credentials", "generated binaries",
                     "design documents", "first-party README and root LICENSE files", "Blender backup files"]})
    return report


def git(repository: Path, *args: str) -> bytes:
    return subprocess.check_output(["git", "-C", str(repository), *args])


def tracked_files(repository: Path, commit: str) -> tuple[str, dict[str, tuple[Path, int, str, int]]]:
    commit = git(repository, "rev-parse", "--verify", f"{commit}^{{commit}}").decode().strip()
    rows = git(repository, "ls-tree", "-rlz", commit).split(b"\0")
    tracked = {}
    for row in rows:
        if not row:
            continue
        info, raw_path = row.split(b"\t", 1)
        mode, kind, oid, _ = info.split()
        if kind != b"blob" or mode not in {b"100644", b"100755"}:
            raise ValueError("Source commit must contain regular tracked files only")
        name = raw_path.decode()
        path = repository / name
        if not path.is_file() or path.is_symlink():
            raise ValueError(f"Materialized source file is missing: {name}")
        blob = git(repository, "cat-file", "blob", oid.decode())
        if blob.startswith(b"version https://git-lfs.github.com/spec/v1\n"):
            match = re.search(rb"oid sha256:([0-9a-f]{64})\nsize ([0-9]+)", blob)
            if not match:
                raise ValueError(f"Invalid Git LFS pointer: {name}")
            expected_sha, expected_size = match[1].decode(), int(match[2])
            if path.stat().st_size != expected_size or digest(path) != expected_sha:
                raise ValueError(f"Git LFS source is missing or modified: {name}; run git lfs pull")
        else:
            expected_sha, expected_size = hashlib.sha256(blob).hexdigest(), len(blob)
            if path.stat().st_size != expected_size or digest(path) != expected_sha:
                raise ValueError(f"Working source differs from pinned commit: {name}")
        # Keep the expected bytes derived from the immutable Git object, not
        # from a later read of the possibly changing working-tree file.
        tracked[name] = (path, 0o755 if mode == b"100755" else 0o644,
                         expected_sha, expected_size)
    return commit, tracked


def archive_members(product: str, tracked: dict) -> dict:
    prefix = "Wormwood" if product == "mirror" else "Prismals"
    result = {name: value for name, value in tracked.items() if name.startswith(prefix + "/")}
    if "SECURITY.md" in tracked:
        result[prefix + "/SECURITY.md"] = tracked["SECURITY.md"]
    for suffix in ("toml", "lock"):
        source = prefix + "/Cargo.standalone." + suffix
        if source not in result:
            raise ValueError(f"Missing committed standalone build input: {source}")
        result[prefix + "/Cargo." + suffix] = result.pop(source)
    # A base-only package never references even the name of an unavailable
    # source manifest as a build dependency; templates are canonical inputs.
    if product == "prismals":
        api = "Wormwood/Modding/API/"
        for name, value in tracked.items():
            if name.startswith(api):
                result["Prismals/Dependencies/mirror-mod-api/" + name[len(api):]] = value
        for name, value in tracked.items():
            if name.startswith("Wormwood/BuildSupport/Licenses/"):
                result["Prismals/BuildSupport/Licenses/" + name.split("Wormwood/BuildSupport/Licenses/", 1)[1]] = value
    return result


def archives(repository: Path, commit: str, tag: str, output: Path) -> list[dict]:
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,70}", tag):
        raise ValueError("Unsafe release tag")
    commit, tracked = tracked_files(repository, commit)
    output.mkdir(parents=True, exist_ok=True)
    results, pending, published = [], [], []
    manifest_partial = None
    try:
        for product in ("mirror", "prismals"):
            name = "Mirror" if product == "mirror" else "Prismals"
            archive = output / f"{name}-{tag}-source.zip"
            if archive.exists():
                raise ValueError(f"Refusing to overwrite released source: {archive}")
            with tempfile.NamedTemporaryFile(prefix=archive.name + ".", suffix=".partial",
                                             dir=output, delete=False) as temporary:
                partial = Path(temporary.name)
            pending.append((partial, archive))
            members = archive_members(product, tracked)
            prefix = f"{name}-source/"
            with zipfile.ZipFile(partial, "w", zipfile.ZIP_DEFLATED, compresslevel=6, allowZip64=True) as bundle:
                for relative, (path, mode, expected_sha, expected_size) in sorted(members.items()):
                    info = zipfile.ZipInfo(prefix + relative, (2026, 1, 1, 0, 0, 0))
                    info.external_attr = (0o100000 | mode) << 16
                    info.compress_type = zipfile.ZIP_DEFLATED
                    copied_sha, copied_size = hashlib.sha256(), 0
                    with path.open("rb") as source, bundle.open(info, "w", force_zip64=True) as destination:
                        for block in iter(lambda: source.read(1024 * 1024), b""):
                            copied_sha.update(block)
                            copied_size += len(block)
                            destination.write(block)
                    if copied_size != expected_size or copied_sha.hexdigest() != expected_sha:
                        raise ValueError(f"Source changed while archiving pinned commit: {relative}")
                provenance = {"schema_version": 1, "repository": REPOSITORY, "commit": commit,
                              "tag": tag, "product": product,
                              "manifest_mapping": {f"{'Wormwood' if product == 'mirror' else 'Prismals'}/Cargo.standalone.toml": "Cargo.toml", "Cargo.standalone.lock": "Cargo.lock"},
                              "files": [{"path": relative, "sha256": expected_sha, "bytes": expected_size}
                                        for relative, (_, _, expected_sha, expected_size) in sorted(members.items())]}
                provenance_info = zipfile.ZipInfo(prefix + "source-provenance.json", (2026, 1, 1, 0, 0, 0))
                provenance_info.external_attr = 0o100644 << 16
                provenance_info.compress_type = zipfile.ZIP_DEFLATED
                bundle.writestr(provenance_info, json.dumps(provenance, indent=2, sort_keys=True) + "\n")
            with zipfile.ZipFile(partial) as bundle:
                failed = bundle.testzip()
                if failed:
                    raise ValueError(f"Source ZIP CRC failure: {failed}")
            results.append({"product": product, "kind": "source", "platform": "source", "filename": archive.name,
                            "bytes": partial.stat().st_size, "sha256": digest(partial), "source_commit": commit})
        # All bytes and CRCs for both products are verified before either public
        # filename appears. A failed second product leaves no first-product ZIP.
        manifest = output.parent / "source-artifacts.json"
        with tempfile.NamedTemporaryFile(prefix=manifest.name + ".", suffix=".partial",
                                         dir=manifest.parent, delete=False) as temporary:
            manifest_partial = Path(temporary.name)
        write_json(manifest_partial, results)
        for _, archive in pending:
            if archive.exists():
                raise ValueError(f"Refusing to overwrite released source: {archive}")
        for partial, archive in pending:
            partial.rename(archive)
            published.append(archive)
        manifest_partial.replace(manifest)
        return results
    except BaseException:
        for archive in published:
            archive.unlink(missing_ok=True)
        raise
    finally:
        for partial, _ in pending:
            partial.unlink(missing_ok=True)
        if manifest_partial is not None:
            manifest_partial.unlink(missing_ok=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="mode", required=True)
    command = modes.add_parser("stage")
    command.add_argument("--workspace", type=Path, required=True)
    command.add_argument("--output", type=Path, required=True)
    command = modes.add_parser("archives")
    command.add_argument("--repository", type=Path, required=True)
    command.add_argument("--commit", required=True)
    command.add_argument("--tag", required=True)
    command.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    result = stage(args.workspace.resolve(), args.output.resolve()) if args.mode == "stage" else archives(
        args.repository.resolve(), args.commit, args.tag, args.output.resolve())
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
