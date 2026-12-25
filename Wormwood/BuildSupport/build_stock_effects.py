#!/usr/bin/env python3
"""Build independent Mirror stock DSP modules, or stage their linked mobile manifests."""
from contextlib import contextmanager
import argparse
from pathlib import Path
import json
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "Modding/StockEffects"
PACKAGES = ["RealTape", "Starried", "Hyacinth", "ColorDistortion", "VinylSim"]


@contextmanager
def processor_sources():
    # Published Mirror checkouts can build their bundled stock snapshots.
    # In the authoring workspace, always compile the DSP from In the Box.
    canonical = ROOT.parent / "InTheBox/modules"
    if not canonical.is_dir():
        yield SOURCE
        return
    paths = {"starried-dsp": "starried-dsp", "realtape-dsp": "realtape-dsp",
             "vinyl-dsp": "vinyl-dsp", "ifs-dsp": "ultra/ifs-dsp",
             "hyacinth-dsp": "hyacinth/crates/hyacinth-dsp"}
    with tempfile.TemporaryDirectory(prefix="mirror-stock-build-") as temp:
        folder = Path(temp) / "StockEffects"
        (folder / "cores").mkdir(parents=True)
        (folder.parent / "API").symlink_to(ROOT / "Modding/API")
        for name in ["Cargo.toml", "Cargo.lock"]:
            shutil.copy2(SOURCE / name, folder / name)
        for name in ["src", "api"]:
            (folder / name).symlink_to(SOURCE / name)
        for core in (SOURCE / "cores").iterdir():
            dest = folder / "cores" / core.name
            dest.mkdir()
            source = canonical / paths[core.name] if core.name in paths else core
            manifest = (source / "Cargo.toml").read_text()
            if core.name == "ifs-dsp":
                manifest = manifest.replace('name = "ultra-ifs-dsp"', 'name = "ifs-dsp"')
            (dest / "Cargo.toml").write_text(manifest)
            for item in source.iterdir():
                if item.name not in ("Cargo.toml", "Cargo.lock", "target", ".git"):
                    (dest / item.name).symlink_to(item)
        subprocess.run(["cargo", "metadata", "--offline", "--format-version", "1"], cwd=folder, stdout=subprocess.DEVNULL, check=True)
        yield folder


def stage(destination, mobile=False):
    if mobile:
        return stage_packages(destination, True, SOURCE)
    with processor_sources() as sources:
        stage_packages(destination, False, sources)
    distribution = ROOT.parent / "InTheBox/dist/Mirror Mod Packages"
    for package_id in ("in-the-box", "real-summer"):
        source = distribution / package_id
        if source.is_dir():
            manifest = json.loads((source / "mod.json").read_text())
            if manifest["id"] != package_id or manifest["kind"] != "mirror-stock":
                raise ValueError(f"Invalid stock package {source}")
            subprocess.run(["codesign", "--verify", source / "lib/stock.dylib"], check=True)
            target = destination / package_id
            target.mkdir(exist_ok=True, parents=True)
            subprocess.run(["cp", "-cR", str(source) + "/.", target], check=True)


def stage_packages(destination, mobile, sources):
    for folder in PACKAGES:
        source = ROOT / "Mods" / folder
        manifest = json.loads((source / "mod.json").read_text())
        package_id = manifest["id"]
        package = destination / package_id
        package.mkdir(parents=True, exist_ok=True)
        if not mobile:
            build = ROOT / "target/stock-effects"
            project = ROOT.parent / "InTheBox/prototypes" / package_id
            if package_id in ("color-distortion","hyacinth") and (project/"panel.rs").is_file():
                # Both interfaces share the same library and per-insert display.
                target = project.parent / "real-summer/target"
                subprocess.run(["cargo","build","--manifest-path",str(project/"Cargo.toml"),
                                "--lib","--release","--offline","--locked","--target-dir",str(target)],check=True)
                processor=target/"release"/("libhyacinth_panel.dylib" if package_id=="hyacinth" else "libcolor_panel.dylib")
            else:
                processor=build/"release/libmirror_stock_effects.dylib"
                subprocess.run(["cargo", "build", "--manifest-path", str(sources / "Cargo.toml"),
                            "--offline", "--locked", "--release", "--target-dir", str(build),
                            "--no-default-features","--features", package_id], check=True)
            lib = package / "lib"
            lib.mkdir(exist_ok=True)
            dest = lib / "stock.dylib"
            with tempfile.TemporaryDirectory(dir=lib) as temp:
                binary = Path(temp) / dest.name
                shutil.copy2(processor,binary)
                subprocess.run(["codesign", "--force", "--sign", "-", binary], check=True)
                binary.replace(dest)
            project = ROOT.parent / "InTheBox/prototypes/starried"
            if package_id == "starried" and (project / "panel.rs").is_file():
                target = project.parent / "real-summer/target"
                subprocess.run(["cargo", "build", "--manifest-path", str(project / "Cargo.toml"),
                                "--lib", "--release", "--offline", "--locked", "--target-dir", str(target)], check=True)
                with tempfile.TemporaryDirectory(dir=lib) as temp:
                    panel = Path(temp) / "panel.dylib"
                    shutil.copy2(target / "release/libstarried_panel.dylib", panel)
                    subprocess.run(["codesign","--force","--sign","-","--identifier","audio.mira.stock.starried.panel",panel],check=True)
                    panel.replace(lib / panel.name)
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
