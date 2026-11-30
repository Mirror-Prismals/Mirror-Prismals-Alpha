"""Render opt-in microphone listening evidence without opening an audio device.

Uses the engine's private integration harnesses, production DSP, capture queue
and DAW take writer. This does not install or launch the game.
"""
from pathlib import Path
import argparse
import hashlib
import json
import os
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "BuildSupport"))
from checked_process import run_checked


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path,
                        default=ROOT / "output/microphone-auditions-20261114")
    args = parser.parse_args()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    sources = [ROOT / path for path in (
        "Audio/PlateAuditionTests.rs", "Audio/EnvironmentAuditionTests.rs",
        "Audio/PlateIntegrationTests.rs", "Audio/plate.rs", "Audio/PlateRoom.rs",
        "Audio/Transport.rs", "Audio/InputCapture.rs", "Audio/LineArray.rs",
        "Audio/chuck.rs", "Audio/acoustic.rs", "Audio/dsp.rs",
        "BaseSystem/LayerTwo/SoundPhysicsSystem.rs", "Workstation/Recording.rs",
        "Workstation/CaptureTimeline.rs", "Workstation/Playback.rs",
        "Theatre/mod.rs", "Theatre/Basement.rs", "Cargo.lock", "Cargo.toml",
        "build.rs", "lib.rs", "Systems/EnvironmentAudioSystem.json",
        "Procedures/Assets/Theatre/venue_mesh.json", "Procedures/theatre_line_array.json",
        "Procedures/Assets/VirtualMicrophone/microphone_mesh.json",
        "BuildSupport/Workstation/render_microphone_auditions.py")]
    for directory in ("Audio", "Workstation", "Terrain", "Theatre", "BaseSystem"):
        sources.extend(sorted((ROOT / directory).rglob("*.rs")))
    sources.extend(sorted((ROOT / "Procedures/chuck/birds").glob("*.ck")))
    sources.extend(sorted((ROOT / "Procedures/chuck/ambient").glob("*.ck")))

    def hashes():
        return {str(path.relative_to(ROOT)): hashlib.sha256(path.read_bytes()).hexdigest()
                for path in sorted(set(sources)) if path.is_file()}

    before = hashes()
    report = {"status": "running", "source_sha256": before,
              "device_opened": False, "native_game_interaction": "not_exercised"}
    report_path = output / "run-report.json"

    def save():
        report_path.write_text(json.dumps(report, indent=2) + "\n")

    save()
    try:
        env = os.environ.copy()
        env["WORMWOOD_MICROPHONE_AUDITION_DIR"] = str(output)
        env.setdefault("RUST_MIN_STACK", "16777216")
        command = ["cargo", "test", "--release", "--offline", "--locked", "--lib",
                   "microphone_auditions", "--", "--ignored", "--test-threads=1", "--nocapture"]
        print("Rendering plate, speaker reamp and outdoor microphone auditions…", flush=True)
        log = output / "audition-tests.log"
        run_checked(command, cwd=ROOT, log=log, timeout=1200, env=env, heartbeat=30)
        passed = sum(int(n) for n in re.findall(r"test result: ok\. (\d+) passed", log.read_text()))
        if passed != 2:
            raise RuntimeError(f"expected two audition harnesses, got {passed}")
        for name in ("plate-manifest.json", "outdoor-manifest.json"):
            json.loads((output / name).read_text())
        wavs = sorted(output.glob("*.wav"))
        if not wavs:
            raise RuntimeError("audition harnesses produced no WAV files")
        report.update(status="passed", tests_passed=passed,
                      wav_sha256={path.name: hashlib.sha256(path.read_bytes()).hexdigest()
                                  for path in wavs})
    except BaseException as error:
        report.update(status="failed", error=str(error))
        raise
    finally:
        after = hashes()
        report["sources_changed_during_render"] = sorted(
            key for key in before.keys() | after.keys() if before.get(key) != after.get(key))
        save()
    print(f"Listening files and gain/pose manifests: {output}", flush=True)


if __name__ == "__main__":
    main()
