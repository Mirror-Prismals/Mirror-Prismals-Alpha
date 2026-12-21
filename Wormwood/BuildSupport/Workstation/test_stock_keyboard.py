"""Check native stock panels against a real GLFW window and the packaged rack."""
import argparse
import os
from pathlib import Path
import shlex
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[2]
DEFAULT = ROOT / "output/macOS/Mirror Mod Packages/in-the-box/lib/stock.dylib"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("module", nargs="?", type=Path, default=DEFAULT)
    parser.add_argument("--legacy", action="store_true",
                        help="Check the Input On fallback for earlier stock modules")
    args = parser.parse_args()
    module = args.module.resolve(strict=True)
    glfw = subprocess.check_output(["pkg-config", "--cflags", "--libs", "glfw3"], text=True)
    with tempfile.TemporaryDirectory(prefix="mirror-stock-keys-") as tmp:
        test = Path(tmp) / "check"
        subprocess.run([
            "xcrun", "clang++", "-std=c++17", "-fobjc-arc", "-DRELEASE=1",
            "-IAudio/Plugins/native", "-IAudio/Plugins/vendor",
            "-IAudio/Plugins/vendor/vst3sdk", "-IAudio/Plugins/vendor/clap/include",
            "-IAudio/Plugins/vendor/clap", *shlex.split(glfw), "-framework", "Cocoa",
            "Audio/Plugins/native/NativeUI.mm", Path(__file__).with_suffix(".mm"),
            "-o", test,
        ], cwd=ROOT, check=True)
        command = [test, module]
        if args.legacy:
            command.append("--legacy")
        subprocess.run(command, cwd=tmp, env=dict(os.environ, HOME=tmp), check=True, timeout=60)


if __name__ == "__main__":
    main()
