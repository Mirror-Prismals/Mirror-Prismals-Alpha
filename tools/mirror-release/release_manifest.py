#!/usr/bin/env python3
"""Hash immutable release assets before uploading or mirroring them."""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import re

REPOSITORY = "Mirror-Prismals/Mirror-Prismals-Alpha"
PLATFORMS = {"source", "macos-aarch64", "linux-x86_64", "windows-x86_64"}


def digest(path: Path) -> str:
    result = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            result.update(chunk)
    return result.hexdigest()


def manifest(directory: Path, tag: str, commit: str, records: list[dict]) -> dict:
    if not re.fullmatch(r"alpha-[A-Za-z0-9._-]+", tag):
        raise ValueError("Invalid alpha release tag")
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ValueError("Expected complete Git source revision")
    filenames, slots = set(), set()
    artifacts = []
    for row in records:
        product, kind, platform = row["product"], row["kind"], row["platform"]
        if product not in {"mirror", "prismals"} or kind not in {"source", "binary"}:
            raise ValueError("Unknown release product or artifact kind")
        if platform not in PLATFORMS or (platform == "source") != (kind == "source"):
            raise ValueError("Artifact platform/kind mismatch")
        slot = (product, platform)
        filename = row["filename"]
        if not isinstance(filename, str) or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]+\.(zip|tar\.gz)", filename):
            raise ValueError("Unsafe artifact filename")
        if slot in slots or filename in filenames:
            raise ValueError("Duplicate artifact")
        path = directory / filename
        if path.is_symlink() or not path.is_file():
            raise ValueError(f"Expected a regular archive: {filename}")
        size, checksum = path.stat().st_size, digest(path)
        if size < 1 or size >= 2 * 1024 ** 3:
            raise ValueError(f"Archive exceeds GitHub per-file release limit: {filename}")
        if row.get("bytes", size) != size or row.get("sha256", checksum) != checksum:
            raise ValueError(f"Artifact changed since validation: {filename}")
        if row.get("source_commit", commit) != commit:
            raise ValueError(f"Artifact built from a different source revision: {filename}")
        artifacts.append(dict(product=product, kind=kind, platform=platform,
                              filename=filename, bytes=size, sha256=checksum,
                              source_commit=commit))
        filenames.add(filename)
        slots.add(slot)
    if not {("mirror", "source"), ("prismals", "source")} <= slots:
        raise ValueError("Both separate source downloads must be included")
    return dict(schema_version=1, repository=REPOSITORY, tag=tag,
                source_commit=commit, artifacts=sorted(artifacts, key=lambda a: a["filename"]))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--public-dir", type=Path, required=True)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--records", type=Path, action="append", required=True)
    args = parser.parse_args()
    rows = []
    for path in args.records:
        value = json.loads(path.read_text())
        if not isinstance(value, list):
            raise ValueError("Artifact record file must contain an array")
        rows.extend(value)
    data = manifest(args.public_dir.resolve(strict=True), args.tag, args.commit, rows)
    output = args.public_dir / "release-manifest.json"
    output.write_text(json.dumps(data, indent=2) + "\n")
    sums = [f"{r['sha256']}  {r['filename']}" for r in data["artifacts"]]
    sums.append(f"{digest(output)}  release-manifest.json")
    (args.public_dir / "SHA256SUMS.txt").write_text("\n".join(sums) + "\n")
    print(output)


if __name__ == "__main__":
    main()
