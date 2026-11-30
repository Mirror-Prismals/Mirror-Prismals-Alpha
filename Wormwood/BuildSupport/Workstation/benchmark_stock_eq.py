#!/usr/bin/env python3
"""Paired native EQ benchmark; standard-library-only, no device/GUI access.

Run while other builds/tests are idle:
  python3 BuildSupport/Workstation/benchmark_stock_eq.py \
    --baseline output/stock-eq-mastering-20261114/baseline --differential

The baseline must contain StockEq.cpp/.h, StockEqDesign.h and StockEqDsp.h.
Both versions use the same harness and O2 flags. Runs alternate baseline/current
order, and the JSON retains every observation rather than discarding outliers.
"""
from __future__ import annotations

import argparse
import array
import hashlib
import json
import math
from pathlib import Path
import platform
import random
import shutil
import statistics
import subprocess
import sys
import time


ROOT = Path(__file__).resolve().parents[2]
FILES = ("StockEq.cpp", "StockEq.h", "StockEqDesign.h", "StockEqDsp.h")


def run(command: list[str]) -> str:
    result = subprocess.run(command, check=True, text=True, capture_output=True)
    return result.stdout


def fingerprint(directory: Path) -> dict[str, str]:
    return {name: hashlib.sha256((directory / name).read_bytes()).hexdigest() for name in FILES}


def save(path: Path, value: object) -> None:
    path.write_text(json.dumps(value, indent=2) + "\n")


def floats(path: Path) -> array.array:
    result = array.array("f")
    result.frombytes(path.read_bytes())
    return result


def difference(a: array.array, b: array.array) -> dict[str, float | int]:
    if len(a) != len(b):
        raise RuntimeError("Differential waveform lengths differ")
    maximum, squared, different = 0.0, 0.0, 0
    for x, y in zip(a, b):
        d = abs(x - y)
        if not math.isfinite(d):
            raise RuntimeError("Nonfinite differential waveform")
        maximum = max(maximum, d)
        squared += d * d
        different += x != y
    return {"samples": len(a), "different_samples": different,
            "max_absolute_error": maximum, "rms_error": math.sqrt(squared / len(a))}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path,
                        default=ROOT / "output/stock-eq-mastering-20261114/baseline")
    parser.add_argument("--output", type=Path, default=ROOT / "output/stock-eq-mastering-20261114")
    parser.add_argument("--compiler", default="clang++")
    parser.add_argument("--repetitions", type=int, default=5)
    parser.add_argument("--frames", type=int, default=524288)
    parser.add_argument("--differential", action="store_true")
    parser.add_argument("--build-only", action="store_true")
    parser.add_argument("--note", default="", help="Record known concurrent activity or other run context")
    args = parser.parse_args()
    if args.repetitions < 1 or args.frames < 1:
        parser.error("repetitions and frames must be positive")
    compiler = shutil.which(args.compiler)
    if compiler is None:
        parser.error("compiler not found")
    args.output = args.output.resolve()
    directories = {"baseline": args.baseline.resolve(),
                   "current": ROOT / "Audio/Plugins/native"}
    hashes = {name: fingerprint(path) for name, path in directories.items()}
    args.output.mkdir(parents=True, exist_ok=True)
    build = args.output / "benchmark-bin"
    build.mkdir(exist_ok=True)
    executables, commands = {}, {}
    for name, path in directories.items():
        exe = build / ("stock-eq-" + name)
        command = [compiler, "-O2", "-DNDEBUG", "-std=c++17", "-I" + str(path),
                   "-I" + str(ROOT / "Audio/Plugins/vendor"), str(Path(__file__).with_suffix(".cpp")),
                   str(path / "StockEq.cpp"), "-o", str(exe)]
        run(command)
        executables[name] = exe
        commands[name] = command
    report = {
        "description": "Paired standalone stereo DSP benchmark; not a device deadline or DAW capacity test.",
        "timing": "Process CPU and monotonic wall clock; signal creation, warmup and checksums excluded.",
        "machine": platform.machine(), "platform": platform.platform(),
        "compiler": run([compiler, "--version"]).splitlines()[0],
        "source_sha256": hashes, "commands": commands, "runs": [], "summaries": [],
        "harness_sha256": {path.name: hashlib.sha256(path.read_bytes()).hexdigest()
                           for path in (Path(__file__), Path(__file__).with_suffix(".cpp"))},
        "background_activity": "Not isolated or monitored; retain both CPU and wall observations.",
        "run_note": args.note,
        "frames_per_run": args.frames, "repetitions": args.repetitions,
        "started_unix_seconds": time.time(),
    }
    save(args.output / "benchmark-build.json", report)
    if args.build_only:
        print("Benchmark binaries built; no measurements run.")
        return
    cases = [(rate, mode) for rate in (48000, 192000) for mode in ("settled", "moving")]
    for rep in range(args.repetitions):
        ordered = list(cases)
        random.Random(76143 + rep).shuffle(ordered)
        for case_index, (rate, mode) in enumerate(ordered):
            names = ("baseline", "current") if (rep + case_index) % 2 == 0 else ("current", "baseline")
            for name in names:
                command = [str(executables[name]), "--rate", str(rate), "--mode", mode,
                           "--frames", str(args.frames), "--block", "128"]
                observation = json.loads(run(command))
                observation.update(version=name, repetition=rep, sequence=len(report["runs"]))
                report["runs"].append(observation)
                save(args.output / "benchmark.partial.json", report)
                print(f"{name:8} {rate:6} {mode:7} rep={rep} "
                      f"cpu={observation['cpu_percent']:.3f}% wall={observation['wall_percent']:.3f}%", flush=True)
    for rate, mode in cases:
        group = {name: [r for r in report["runs"] if r["version"] == name
                        and r["sample_rate"] == rate and r["mode"] == mode] for name in directories}
        summary = {"sample_rate": rate, "mode": mode}
        for name, values in group.items():
            summary[name] = {metric: statistics.median(r[metric] for r in values)
                             for metric in ("cpu_percent", "wall_percent", "initialization_cpu_seconds",
                                            "initialization_wall_seconds", "checksum", "rms", "peak")}
            summary[name]["pcm_hashes"] = sorted({r["pcm_hash"] for r in values})
        summary["cpu_speedup"] = summary["baseline"]["cpu_percent"] / summary["current"]["cpu_percent"]
        summary["cpu_reduction_percent"] = 100 * (1 - 1 / summary["cpu_speedup"])
        summary["wall_speedup"] = summary["baseline"]["wall_percent"] / summary["current"]["wall_percent"]
        report["summaries"].append(summary)
    report["finished_unix_seconds"] = time.time()
    if hashes != {name: fingerprint(path) for name, path in directories.items()}:
        raise RuntimeError("DSP sources changed during benchmark; rerun against stable sources")
    save(args.output / "benchmark.json", report)

    if args.differential:
        results = []
        frames = min(args.frames, 131072)
        for rate, mode in cases:
            wave = {}
            for name in directories:
                path = build / f"{name}-{rate}-{mode}.f32"
                run([str(executables[name]), "--rate", str(rate), "--mode", mode,
                     "--frames", str(frames), "--block", "128", "--dump", str(path)])
                wave[name] = floats(path)
            results.append({"sample_rate": rate, "mode": mode, "comparison": "baseline/current",
                            **difference(wave["baseline"], wave["current"])})
            if mode == "moving":
                for block in (1, 7, 511, 2048):
                    path = build / f"current-{rate}-{mode}-{block}.f32"
                    run([str(executables["current"]), "--rate", str(rate), "--mode", mode,
                         "--frames", str(frames), "--block", str(block), "--dump", str(path)])
                    diff = difference(wave["current"], floats(path))
                    results.append({"sample_rate": rate, "mode": mode,
                                    "comparison": "current/host partition", "host_block": block, **diff})
                    if diff["different_samples"]:
                        raise RuntimeError("Current DSP depends on host partition")
        save(args.output / "differential.json", {"source_sha256": hashes, "results": results})
    print("Saved", args.output / "benchmark.json")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, RuntimeError, subprocess.CalledProcessError) as exc:
        print(exc, file=sys.stderr)
        if isinstance(exc, subprocess.CalledProcessError):
            print(exc.stdout, file=sys.stderr)
            print(exc.stderr, file=sys.stderr)
        sys.exit(1)
