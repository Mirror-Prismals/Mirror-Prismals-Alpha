#!/usr/bin/env python3
"""Validate the celestial scene shaders without compiling the engine.

Snapshots sources before checking them. Shader generation runs only in that
snapshot, so this check never rewrites working-tree shaders. Naga is built in a
small, offline Cargo project with its own target directory and build lock.
"""
from pathlib import Path
import argparse
import datetime
import hashlib
import json
import re
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[2]
SHADERS = ("triangle.gl.frag", "triangle.frag", "scene.ios.frag", "triangle.wgsl")
HARNESS = r'''
use std::{env, fs, process};
fn main() {
    let mut failed = false;
    for path in env::args().skip(1) {
        let result = (|| -> Result<(), String> {
            let source = fs::read_to_string(&path).map_err(|e| e.to_string())?;
            let module = naga::front::wgsl::parse_str(&source)
                .map_err(|e| e.emit_to_string(&source))?;
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            ).validate(&module).map_err(|e| format!("{e:?}"))?;
            Ok(())
        })();
        match result {
            Ok(()) => println!("PASS {path}"),
            Err(error) => { eprintln!("FAIL {path}:\n{error}"); failed = true; }
        }
    }
    if failed { process::exit(1); }
}
'''


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output-dir", type=Path,
                        default=ROOT / "output/checks/celestial-validator")
    args = parser.parse_args()
    base = args.output_dir.resolve()
    run_dir = base / datetime.datetime.now().strftime("run-%Y%m%d-%H%M%S-%f")
    snapshot = run_dir / "snapshot"
    run_dir.mkdir(parents=True)
    report = {"status": "running", "source_root": str(ROOT), "checks": {},
              "scope": "GL/GLES/Vulkan fragment compile, WGSL validation including deferred sky, generator freshness/idempotence; no runtime or performance claims"}

    def save():
        (run_dir / "report.json").write_text(json.dumps(report, indent=2) + "\n")

    def run(name, command, timeout=180):
        command = [str(value) for value in command]
        print(name, flush=True)
        try:
            log_path = run_dir / (name + ".log")
            with log_path.open("w") as log:
                result = subprocess.run(command, cwd=snapshot, stdout=log,
                                        stderr=subprocess.STDOUT, text=True, timeout=timeout)
            text = log_path.read_text()
            ok = result.returncode == 0
            detail = {"passed": ok, "command": command, "exit_code": result.returncode}
        except (OSError, subprocess.TimeoutExpired) as error:
            text = str(error) + "\n"
            ok = False
            detail = {"passed": False, "command": command, "error": str(error)}
        (run_dir / (name + ".log")).write_text(text)
        report["checks"][name] = detail
        save()
        if not ok:
            print(text[-6000:], file=sys.stderr, flush=True)
        return ok

    try:
        paths = ["BuildSupport/generate_sky_shaders.py",
                 "Procedures/Atmosphere/sky_palette.json",
                 "Procedures/Atmosphere/celestial.glsl",
                 "Render/WorldBackdropWebGPU.rs",
                 "Render/CloudResolution.rs"]
        paths += ["Procedures/Shaders/" + name for name in SHADERS]
        report["source_sha256"] = {}
        for relative in paths:
            data = (ROOT / relative).read_bytes()
            target = snapshot / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(data)
            report["source_sha256"][relative] = hashlib.sha256(data).hexdigest()
        save()

        original = {name: (snapshot / "Procedures/Shaders" / name).read_bytes()
                    for name in SHADERS}
        if run("generate-first", [sys.executable, "BuildSupport/generate_sky_shaders.py"]):
            first = {name: (snapshot / "Procedures/Shaders" / name).read_bytes()
                     for name in SHADERS}
            stale = [name for name in SHADERS if original[name] != first[name]]
            report["checks"]["generated-sources-current"] = {"passed": not stale,
                                                               "stale": stale}
            if run("generate-second", [sys.executable, "BuildSupport/generate_sky_shaders.py"]):
                changed = [name for name in SHADERS
                           if first[name] != (snapshot / "Procedures/Shaders" / name).read_bytes()]
                report["checks"]["generator-idempotent"] = {"passed": not changed,
                                                              "changed": changed}
        # Compile the exact working-tree snapshot, not silently corrected output.
        for name, data in original.items():
            (snapshot / "Procedures/Shaders" / name).write_bytes(data)

        for name in ("triangle.gl.frag", "scene.ios.frag"):
            run("glsl-" + name, ["glslangValidator", "-S", "frag",
                                  snapshot / "Procedures/Shaders" / name])
        run("glsl-vulkan", ["glslangValidator", "-V", "-S", "frag",
                              snapshot / "Procedures/Shaders/triangle.frag",
                              "-o", run_dir / "triangle.frag.spv"])

        harness = base / "harness"
        (harness / "src").mkdir(parents=True, exist_ok=True)
        (harness / "Cargo.toml").write_text('''[package]
name = "celestial-validator"
version = "0.1.0"
edition = "2024"
[workspace]
[dependencies]
naga = { version = "=27.0.3", features = ["wgsl-in"] }
''')
        (harness / "src/main.rs").write_text(HARNESS)
        wgsl = snapshot / "Procedures/Shaders/triangle.wgsl"
        inputs = [wgsl]
        deferred = (snapshot / "Render/WorldBackdropWebGPU.rs").read_text()
        match = re.search(r'const\s+SKY_FRAGMENT\s*:\s*&str\s*=\s*r#"(.*?)"#;',
                          deferred, re.S)
        if match:
            composed = run_dir / "deferred-sky.wgsl"
            composed.write_text(wgsl.read_text() + "\n" + match[1])
            inputs.append(composed)
        else:
            report["checks"]["deferred-entry-extracted"] = {"passed": False,
                "error": "Could not find the SKY_FRAGMENT raw string"}
        separated = (snapshot / "Render/CloudResolution.rs").read_text()
        match = re.search(r'const\s+SEPARATED_SKY\s*:\s*&str\s*=\s*r#"(.*?)"#;', separated, re.S)
        if match:
            composed = run_dir / "separated-sky.wgsl"
            composed.write_text(wgsl.read_text() + "\n" + match[1])
            inputs.append(composed)
        else:
            report["checks"]["separated-sky-entry-extracted"] = {"passed": False,
                "error": "Could not find the SEPARATED_SKY raw string"}
        if run("build-naga", ["cargo", "build", "--offline", "--manifest-path",
                                harness / "Cargo.toml", "--target-dir", base / "target"], 300):
            run("validate-wgsl", [base / "target/debug/celestial-validator", *inputs])
        report["status"] = "passed" if all(c["passed"] for c in report["checks"].values()) else "failed"
    except Exception as error:
        report["status"] = "failed"
        report["error"] = str(error)
        print(str(error), file=sys.stderr)
    finally:
        save()
    print(f"{report['status'].upper()}: {run_dir / 'report.json'}", flush=True)
    return 0 if report["status"] == "passed" else 1


if __name__ == "__main__":
    sys.exit(main())
