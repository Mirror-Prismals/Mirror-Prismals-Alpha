"""Offline title-art bake. Does not run during game startup."""
from pathlib import Path
import subprocess,tempfile
root=Path(__file__).resolve().parents[2]
with tempfile.TemporaryDirectory(prefix='mirror-title-art-') as temp:
    exe=Path(temp)/'bake'
    subprocess.run(['xcrun','clang','-fobjc-arc','-framework','Foundation','-framework','CoreGraphics','-framework','ImageIO',str(root/'BuildSupport/Graphics/bake_title_logo.m'),'-o',str(exe)],check=True)
    subprocess.run([str(exe),str(root)],check=True)
