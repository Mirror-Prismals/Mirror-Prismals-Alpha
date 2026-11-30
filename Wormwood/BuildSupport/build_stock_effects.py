#!/usr/bin/env python3
"""Build independent Mirror stock DSP modules, or stage their linked mobile manifests."""
import argparse
from pathlib import Path
import json
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "Modding/StockEffects"
PACKAGES = ["RealTape", "Starried", "Hyacinth", "ColorDistortion", "VinylSim"]


def stage(destination, mobile=False):
    for folder in PACKAGES:
        source = ROOT / "Mods" / folder
        manifest = json.loads((source / "mod.json").read_text())
        package_id = manifest["id"]
        package = destination / package_id
        package.mkdir(parents=True, exist_ok=True)
        if not mobile:
            build = ROOT / "target/stock-effects"
            subprocess.run(["cargo", "build", "--manifest-path", str(SOURCE / "Cargo.toml"),
                            "--offline", "--locked", "--release", "--target-dir", str(build),
                            "--no-default-features","--features", package_id], check=True)
            lib = package / "lib"
            lib.mkdir(exist_ok=True)
            dest = lib / "stock.dylib"
            with tempfile.TemporaryDirectory(dir=lib) as temp:
                binary = Path(temp) / dest.name
                shutil.copy2(build / "release/libmirror_stock_effects.dylib", binary)
                subprocess.run(["codesign", "--force", "--sign", "-", binary], check=True)
                binary.replace(dest)
        if (source / "LICENSES").is_dir():
            shutil.copytree(source / "LICENSES", package / "LICENSES", dirs_exist_ok=True)
        common = ROOT / "BuildSupport/Licenses"
        for name in ["serde_json-1.0.145-MIT.txt", "serde_core-1.0.229-MIT.txt",
                     "itoa-1.0.18-MIT.txt", "memchr-2.8.3-MIT.txt", "ryu-1.0.23-Apache-2.0.txt"]:
            notices = package / "LICENSES"
            notices.mkdir(exist_ok=True)
            shutil.copy2(common / name, notices / name)
        for filename in ["LICENSE","THIRD_PARTY_NOTICES.md"]:
            if filename == "LICENSE" and not (ROOT / filename).is_file():
                shutil.copy2(common / "Mirror-Historical-Apache-2.0.txt",
                             package / "LICENSES/Mirror-Historical-Apache-2.0.txt")
            else:
                shutil.copy2(ROOT / filename, package / filename)
        shutil.copy2(source / "mod.json", package / "mod.json")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--mobile", action="store_true")
    args = parser.parse_args()
    stage(args.destination, args.mobile)
