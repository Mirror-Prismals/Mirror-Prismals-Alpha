#!/usr/bin/env python3
"""Build the matching-bitness VST2 executables used by Mirror on Windows."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "Platform/Vst2Compat/native_worker/Cargo.toml"
TARGETS = {
    "x86": ("i686-pc-windows-gnullvm", "i686-w64-mingw32-clang"),
    "x64": ("x86_64-pc-windows-gnu", "x86_64-w64-mingw32-gcc"),
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--install-dir", type=Path, default=ROOT / "build/vst2-compat")
    parser.add_argument("--arch", choices=TARGETS, action="append")
    args = parser.parse_args()
    target_dir = ROOT / "target/vst2-native"
    artifacts = []
    for architecture in dict.fromkeys(args.arch or TARGETS):
        target, compiler = TARGETS[architecture]
        environment = os.environ.copy()
        linker = "CARGO_TARGET_" + target.upper().replace("-", "_") + "_LINKER"
        if (path := shutil.which(compiler)) and linker not in environment:
            environment[linker] = path
        subprocess.run(
            ["cargo", "build", "--release", "--locked", "--target", target,
             "--target-dir", str(target_dir), "--manifest-path", str(MANIFEST)],
            cwd=MANIFEST.parent, env=environment, check=True,
        )
        artifacts.append((target_dir / target / "release/mirror-vst2-worker.exe", architecture))
    args.install_dir.mkdir(parents=True, exist_ok=True)
    for source, architecture in artifacts:
        destination = args.install_dir / f"mirror-vst2-worker-{architecture}.exe"
        staged = destination.with_suffix(".tmp")
        shutil.copyfile(source, staged)
        staged.replace(destination)
        print(destination)


if __name__ == "__main__":
    main()
