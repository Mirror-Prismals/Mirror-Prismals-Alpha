#!/usr/bin/env python3
"""Reproduce the frozen Cardinal ambient stars; never called at app startup."""
from __future__ import annotations

import argparse
import hashlib
import json
import math
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[2]
SOURCE = Path(__file__).with_suffix(".cpp")
DESTINATION = ROOT / "Procedures/Assets/SampleGalaxy"
PARTICLE_COUNT = 42_000
STRIDE = 14 * 4
EXPECTED_SHA256 = "c60b2b0eef47217671118fb6837073423c5b2d834ace3f74fd2e07f31e7cd192"
REFERENCE_SHA256 = "b7772597f8285b9d065263a9db2ab4ca859a1026eb01cc69a544cddda7a45d50"
REFERENCE_FUNCTION_SHA256 = "f2853e2a529b0ea62ca263f78ed50329a2c53a5894e2d38d8cca287d1398def1"


def validate(data: bytes) -> dict:
    if len(data) != PARTICLE_COUNT * STRIDE:
        raise ValueError(f"Expected {PARTICLE_COUNT * STRIDE} bytes, received {len(data)}")
    digest = hashlib.sha256(data).hexdigest()
    if digest != EXPECTED_SHA256:
        raise ValueError(f"Reference population changed: {digest}; no asset was published")
    populations: dict[str, int] = {}
    for row in struct.iter_unpack("<14f", data):
        if not all(math.isfinite(value) for value in row):
            raise ValueError("Nonfinite particle")
        if row[8] not in (0.0, 6.0, 10.0) or any(row[10:]):
            raise ValueError("Invalid ambient particle material or reserved detail")
        material = str(int(row[8]))
        populations[material] = populations.get(material, 0) + 1
    return populations


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="Check the shipped asset without compiling")
    parser.add_argument("--output", type=Path, default=DESTINATION)
    parser.add_argument("--cxx", default="clang++")
    parser.add_argument("--glm-include", type=Path, help="Directory containing glm/glm.hpp")
    args = parser.parse_args()
    output = args.output.resolve()
    if args.check:
        data = (output / "ambient.bin").read_bytes()
        populations = validate(data)
        manifest = json.loads((output / "manifest.json").read_text())
        if manifest["sha256"] != EXPECTED_SHA256 or manifest["count"] != PARTICLE_COUNT:
            raise ValueError("Manifest disagrees with the frozen reference")
        print(f"Sample Galaxy: {PARTICLE_COUNT} reference particles, {len(data)} bytes, {populations}")
        return

    compiler = shutil.which(args.cxx)
    if compiler is None:
        raise ValueError(f"C++ compiler not found: {args.cxx}")
    includes = [args.glm_include] if args.glm_include else [
        Path("/opt/homebrew/include"), Path("/usr/local/include"), Path("/usr/include")]
    glm = next((path for path in includes if path and (path / "glm/glm.hpp").is_file()), None)
    if glm is None:
        raise ValueError("GLM headers not found; pass --glm-include")
    compiler_version = subprocess.check_output([compiler, "--version"], text=True).splitlines()[0]
    with tempfile.TemporaryDirectory(prefix="wormwood-sample-galaxy-") as temporary:
        directory = Path(temporary)
        binary = directory / "generate_sample_galaxy"
        subprocess.run([compiler, "-std=c++17", "-O2", "-I", str(glm), str(SOURCE), "-o", str(binary)], check=True)
        first, second = directory / "first.bin", directory / "second.bin"
        details = json.loads(subprocess.check_output([str(binary), str(first)], text=True))
        repeated = json.loads(subprocess.check_output([str(binary), str(second)], text=True))
        data = first.read_bytes()
        populations = validate(data)
        if data != second.read_bytes() or details != repeated:
            raise ValueError("Repeated generation differed; no asset was published")
    manifest = {
        "schema_version": 1,
        "asset": "ambient.bin",
        "encoding": "little-endian IEEE-754 float32",
        "stride_bytes": STRIDE,
        "attributes": {"position": [0, 3], "color": [12, 3], "style": [24, 4], "detail": [40, 4]},
        **details,
        "sha256": EXPECTED_SHA256,
        "ambient_material_counts": populations,
        "defaults": {"yaw": -0.15, "pitch": 0.68, "zoom": 11.5, "rotation_speed": -0.012,
                     "brightness": 1.0, "particle_scale": 1.0, "dust_strength": 0.62, "bulge_size": 1.0},
        "reference": {"source": "Salamander137/BaseSystem/SampleGalaxySystem.cpp",
                      "source_sha256": REFERENCE_SHA256,
                      "functions": ["semanticArmAngle", "semanticArmPosition", "stellarContinuum", "generateAmbientParticles"],
                      "functions_sha256": REFERENCE_FUNCTION_SHA256,
                      "random_engine": "std::mt19937(1337)",
                      "distributions": "libc++ uniform_real_distribution<float>, normal_distribution<float>"},
        "generator": {"source": str(SOURCE.relative_to(ROOT)), "source_sha256": hashlib.sha256(SOURCE.read_bytes()).hexdigest(),
                      "compiler": compiler_version, "flags": ["-std=c++17", "-O2"]},
        "policy": "Frozen reference geometry. Offline generation only; regeneration must match the pinned population hash.",
    }
    output.mkdir(parents=True, exist_ok=True)
    (output / "ambient.bin").write_bytes(data)
    (output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    print(f"Published {PARTICLE_COUNT} reference particles to {output}; deterministic repeat passed")


if __name__ == "__main__":
    main()
