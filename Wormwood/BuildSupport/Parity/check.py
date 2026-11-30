#!/usr/bin/env python3
"""Portable structural and shared-behavior checks, without launching the app."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

HERE=Path(__file__).resolve().parent
arguments=sys.argv[1:]
menu="--menu" in arguments
arguments=[arg for arg in arguments if arg!="--menu"]
subprocess.run([sys.executable,str(HERE/"audit.py"),*arguments],check=True)
subprocess.run([sys.executable,"-m","unittest","discover","-s",str(HERE),"-p","test_*.py"],check=True)
with tempfile.TemporaryDirectory(prefix="mirror-parity-") as folder:
    binary=Path(folder)/("shared.exe" if os.name=="nt" else "shared")
    subprocess.run(["rustc","--edition=2024","--test",str(HERE/"shared.rs"),"-o",str(binary)],check=True)
    subprocess.run([str(binary)],check=True)
if menu:
    subprocess.run([sys.executable,"-m","unittest","discover","-s",str(HERE.parent/"macOS"),"-p","test_pause_input.py"],check=True)
    subprocess.run(["cargo","test","--offline","--locked","--lib","pause_menu::tests"],cwd=HERE.parents[1],check=True)
    subprocess.run(["cargo","test","--offline","--locked","--lib","title_camera_prepares_complete_weather"],cwd=HERE.parents[1],check=True)
    subprocess.run(["cargo","test","--offline","--locked","--lib","instance_launcher::tests"],cwd=HERE.parents[1],check=True)
