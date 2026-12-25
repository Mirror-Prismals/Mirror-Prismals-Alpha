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
    # Exercise the same production workflows in the Mac, Windows and Linux
    # build paths. Host fixtures need more stack than libtest's small default.
    # This environment is scoped to cargo test and never changes the player.
    cases = [
        "pause_menu::tests", "title_camera_prepares_complete_weather", "instance_launcher::tests",
        "instance_launcher::trust::tests", "preset_roundtrip_keeps_full_plugin_state",
        "project_metronome_keeps_local_bpm_and_manual_count_in", "instance_launcher::catalog::tests",
        "desktop_overlay::", "computer_tests::", "startup_reset_faces_the_monitor",
        "source_inventory_uses_contract_paths", "remote_preservation_tests::", "remote_metadata_tests::",
        "project_world_never_uses_standalone_recovery", "project_invalid_current_is_preserved",
        "workstation_project_hooks_save_and_open_through_host", "project_round_trip_preserves_pcm",
        "gear_opens_settings_on_click", "audio_settings::privacy_tests", "jack_inventory_requires",
        "workstation_decorative_controls_follow_panel_tables", "live_browser_uses_embedded_glyphs",
        "sparse_tile_matches_eager_cover", "parallel_material_matches_serial",
    ]
    test_env = dict(os.environ, RUST_MIN_STACK="33554432")
    subprocess.run(["cargo","test","--offline","--locked","--lib","--",*cases,"--test-threads=2"],
                   cwd=HERE.parents[1],env=test_env,check=True)
