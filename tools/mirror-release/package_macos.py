#!/usr/bin/env python3
"""Distribute the normal Mirror build and a separate, signed Prismals mod.

No credentials are accepted here. The caller names an existing Keychain profile.
The source commit must already exist in the official source repository.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import zipfile

WORKSPACE = Path(__file__).resolve().parents[2]
REPOSITORY = "Mirror-Prismals/Mirror-Prismals-Alpha"
MACHO_MAGIC = {bytes.fromhex(s) for s in (
    "feedface", "cefaedfe", "feedfacf", "cffaedfe", "cafebabe", "bebafeca")}


def run(*args: object) -> str:
    result = subprocess.run([str(a) for a in args], check=True, text=True,
                            stdout=subprocess.PIPE)
    return result.stdout


def sha256(path: Path) -> str:
    value = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            value.update(block)
    return value.hexdigest()


def write_json(path: Path, value: object) -> None:
    path.write_text(json.dumps(value, indent=2) + "\n")


def macho(path: Path) -> bool:
    if path.is_symlink() or not path.is_file():
        return False
    with path.open("rb") as stream:
        return stream.read(4) in MACHO_MAGIC


def zip_directory(directory: Path, output: Path) -> None:
    if output.exists():
        raise RuntimeError(f"Refusing to replace a released archive: {output}")
    run("ditto", "-c", "-k", "--sequesterRsrc", "--keepParent", directory, output)
    with zipfile.ZipFile(output) as archive:
        bad = archive.testzip()
        if bad:
            raise RuntimeError(f"ZIP CRC failed: {bad}")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--identity", required=True)
    parser.add_argument("--notary-profile", required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--jack-prefix", type=Path, required=True)
    parser.add_argument("--runtime-sources", type=Path, required=True)
    args = parser.parse_args()
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,70}", args.tag):
        parser.error("Tag must be a safe release path component")
    if not re.fullmatch(r"[0-9a-f]{40}", args.commit):
        parser.error("Commit must be the full official source SHA")
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    stage = output / "macos-stage"
    if stage.exists():
        raise RuntimeError(f"Staging already exists; inspect it before retrying: {stage}")
    stage.mkdir()
    print("Staging the normal Mirror apps and separate Prismals mod.", flush=True)
    package = stage / "Mirror-macOS-AppleSilicon"
    package.mkdir()
    normal = WORKSPACE / "Wormwood/output/macOS"
    apps = ["Mirror.app", "Mirror Launcher.app", "Mirror Installer.app"]
    for name in apps:
        run("ditto", normal / name, package / name)
    mod = stage / "Prismals"
    run("ditto", normal / "Mirror Mod Packages/prismals", mod)
    sys.path.insert(0, str(WORKSPACE / "Wormwood/BuildSupport/macOS"))
    from mod_trust import check_prismals_source, record_release_prismals
    check_prismals_source(package / "Mirror.app", mod)
    # The mod's matching complete source is a separate GitHub release asset.
    # Its runtime package retains notices but needs no duplicate authoring tree.
    if (mod / "Source").is_dir():
        shutil.rmtree(mod / "Source")
    for directory in (package, mod):
        for child in directory.rglob(".DS_Store"):
            child.unlink()
    app = package / "Mirror.app"
    print("Bundling replaceable audio/graphics runtime libraries.", flush=True)
    run("python3", WORKSPACE / "Wormwood/BuildSupport/macOS/bundle_runtime.py",
        app, "--jack-prefix", args.jack_prefix.resolve(),
        "--source-materials", args.runtime_sources.resolve())
    info_path = app / "Contents/Resources/build-info.json"
    info = json.loads(info_path.read_text())
    info.update(source_repository=f"https://github.com/{REPOSITORY}",
                release_source_commit=args.commit, release_tag=args.tag,
                source_path="Wormwood")
    write_json(info_path, info)
    # Sign any resource helpers as well as the top-level binaries handled by
    # sign_release.py. Do not rely on --deep signing to repair nested code.
    for binary in sorted(app.rglob("*")):
        if macho(binary) and "Resources" in binary.relative_to(app).parts:
            run("codesign", "--force", "--options", "runtime", "--timestamp",
                "--sign", args.identity, binary)
    for binary in sorted(mod.rglob("*")):
        if macho(binary):
            run("codesign", "--force", "--options", "runtime", "--timestamp",
                "--sign", args.identity, binary)
            run("codesign", "--verify", "--strict", binary)
    write_json(mod / "release-provenance.json", {
        "repository": REPOSITORY, "commit": args.commit, "tag": args.tag,
        "source_path": "Prismals", "platform": "macos-aarch64"})
    record_release_prismals(app, mod)
    run("python3", WORKSPACE / "Wormwood/BuildSupport/macOS/sign_release.py",
        app, "--identity", args.identity)
    for name in ("engine-entitlements.plist", "audio-entitlements.plist", "runtime-manifest.json"):
        helper = package / name
        if helper.is_file():
            shutil.copy2(helper, output / name)
            helper.unlink()
    for name in apps[1:]:
        run("codesign", "--force", "--options", "runtime", "--timestamp",
            "--sign", args.identity, package / name)
    for name in apps:
        run("codesign", "--verify", "--deep", "--strict", package / name)
    print("Developer ID signatures verified; checking the separate mod.", flush=True)
    run("python3", WORKSPACE / "Prismals/verify_package.py", "--engine",
        app / "Contents/MacOS/wormwood-engine", "--assets",
        app / "Contents/Resources/EngineAssets", "--package", mod)
    submission = output / f"{args.tag}-macos-notary.zip"
    zip_directory(stage, submission)
    print("Submitting the signed apps and mod to Apple for notarization.", flush=True)
    result = run("xcrun", "notarytool", "submit", submission,
                 "--keychain-profile", args.notary_profile, "--wait",
                 "--timeout", "30m", "--output-format", "json")
    (output / "macos-notarization.json").write_text(result)
    if json.loads(result).get("status") != "Accepted":
        raise RuntimeError("Apple did not accept the notarization submission")
    print("Apple accepted the submission. Stapling tickets and creating final downloads.", flush=True)
    for name in apps:
        run("xcrun", "stapler", "staple", package / name)
        run("xcrun", "stapler", "validate", package / name)
        run("spctl", "--assess", "--type", "execute", "--verbose=2", package / name)
    public = output / "public"
    public.mkdir(exist_ok=True)
    archives = [(package, f"Mirror-{args.tag}-macOS-arm64.zip", "mirror"),
                (mod, f"Prismals-{args.tag}-macOS-arm64.zip", "prismals")]
    records = []
    for directory, filename, product in archives:
        archive = public / filename
        zip_directory(directory, archive)
        records.append({"product": product, "kind": "binary", "platform": "macos-aarch64",
                        "filename": filename, "bytes": archive.stat().st_size,
                        "sha256": sha256(archive), "source_commit": args.commit})
    write_json(output / "macos-artifacts.json", records)
    print(json.dumps(records, indent=2))


if __name__ == "__main__":
    main()
