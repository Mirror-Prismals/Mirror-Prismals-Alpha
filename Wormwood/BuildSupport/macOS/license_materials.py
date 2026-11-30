"""Preserve runtime notice/build evidence; this does not grant release clearance.

Called only while staging unsigned app resources. Never point this at an already
signed/distributed app. Hashes here identify pre-signing files, not final releases.
"""
import hashlib
import json
import shutil
from pathlib import Path

NOTICE_NAMES = {"license", "copying", "copyright", "notice", "authors"}
METADATA_NAMES = {"INSTALL_RECEIPT.json", "sbom.spdx.json"}


def digest(path):
    result = hashlib.sha256()
    with Path(path).open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            result.update(block)
    return result.hexdigest()


def write_json(path, value):
    Path(path).write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")


def stage_engine_licenses(root, assets):
    """Stage the upstream ChucK and embedded dependency notices."""
    root, assets = Path(root), Path(assets)
    destination = assets / "ThirdPartyLicenses" / "ChucK"
    destination.mkdir(parents=True, exist_ok=True)
    for name in ("CHUCK-LICENSE.MIT", "CHUCK-LICENSE.GPL"):
        shutil.copy2(root / "Audio/native" / name, destination / name)
    materials = root / "BuildSupport/Licenses"
    embedded = destination.parent / "libsndfile"
    embedded.mkdir(exist_ok=True)
    shutil.copy2(materials / "libsndfile-NOTICE.txt", embedded / "libsndfile-NOTICE.txt")
    shutil.copy2(materials / "LGPL-2.1.txt", embedded / "libsndfile-LGPL-2.1.txt")
    shutil.copy2(materials / "GSM-COPYRIGHT.txt", embedded / "GSM-COPYRIGHT.txt")
    historical = root / "LICENSE"
    if not historical.is_file():
        historical = materials / "Mirror-Historical-Apache-2.0.txt"
    shutil.copy2(historical, destination.parent / "HISTORICAL-APACHE-2.0.txt")
    (destination.parent / "HISTORICAL-LICENSE-NOTICE.txt").write_text(
        "The accompanying historical Apache text preserves evidence of earlier grants.\n"
        "It is not a new blanket license for the current proprietary product.\n"
        "Third-party Apache-licensed components retain their own grants and notices.\n")
    paths = [root / "Audio/native/CMakeLists.txt", root / "build.rs"]
    paths.extend(sorted((root / "Audio/native/chuck").glob("*")))
    records = [{"path": str(p.relative_to(root)), "sha256": digest(p)} for p in paths if p.is_file()]
    write_json(destination / "source-provenance.json", {
        "schema_version": 1,
        "purpose": "Source fingerprint only; this is not corresponding source or a license grant.",
        "files": records,
        "unresolved": [
            "Confirm MIT option covers the exact vendored ChucK helpers with older GPL headers.",
            "Embedded util_sndfile.c includes LGPL libsndfile and GSM code; review separate source/relinking obligations.",
        ],
    })


def package_root(source):
    """Resolve Homebrew's formula/version coordinate, not a symlink spelling."""
    source = Path(source).resolve(strict=True)
    for parent in source.parents:
        if parent.parent.parent.name == "Cellar":
            return parent
    raise ValueError(f"No reviewed runtime package root for {source.name}")


def stage_runtime_licenses(mapping, app, *, output_dir=None, hash_stage="after install-name rewriting, before code signing"):
    """Copy license evidence for the whole actual dynamically bundled closure.

    A new runtime with no package or notice evidence fails staging explicitly.
    Existing known gaps are recorded, not silently converted into a clearance.
    """
    app = Path(app).resolve()
    destination = Path(output_dir) if output_dir is not None else app / "Contents/Resources/RuntimeLicenses"
    groups = {}
    for source, bundled in mapping.items():
        source, bundled = Path(source).resolve(strict=True), Path(bundled).resolve(strict=True)
        package = package_root(source)
        groups.setdefault(package, []).append((source, bundled))
    # Validate all groups before writing any resources.
    notices = {}
    for package in groups:
        notices[package] = [p for p in sorted(package.iterdir()) if p.is_file() and
                            p.name.lower().split(".")[0] in NOTICE_NAMES]
        if not notices[package]:
            raise ValueError(f"Missing upstream notice for {package.parent.name}/{package.name}")
    destination.mkdir(parents=True, exist_ok=True)
    records = []
    for package, binaries in sorted(groups.items()):
        name, version = package.parent.name, package.name
        folder = destination / name / version
        folder.mkdir(parents=True, exist_ok=True)
        evidence = notices[package] + [package / p for p in sorted(METADATA_NAMES) if (package / p).is_file()]
        evidence.extend(sorted((package / ".brew").glob("*.rb")))
        materials = []
        for source in evidence:
            target = folder / ("formula-" + source.name if source.parent.name == ".brew" else source.name)
            shutil.copy2(source, target)
            materials.append({"path": str(target.relative_to(destination)), "sha256": digest(target)})
        records.append({
            "package": name, "version": version, "materials": materials,
            "binaries": [{"source_file": str(source.relative_to(package)),
                          "source_sha256": digest(source),
                          "bundled": str(bundled.relative_to(app)),
                          "pre_signing_sha256": digest(bundled)} for source, bundled in binaries],
        })
    unresolved = [
        "This inventory preserves notices and build evidence, not complete corresponding source.",
        "Confirm complete JACK GPL source delivery/build materials and LGPL client replaceability.",
        "Review Aften LGPL source/replaceability when present.",
        "Review statically embedded ChucK/libsndfile/GSM separately in EngineAssets/ThirdPartyLicenses/ChucK.",
        "Reconcile proprietary product terms with own-code Apache metadata without changing third-party grants.",
    ]
    if any(package.parent.name == "berkeley-db@5" for package in groups):
        unresolved.insert(1, "Berkeley DB Sleepycat source condition remains unresolved; evaluate a JACK build without optional DB support.")
    inventory = {"schema_version": 1, "release_clearance": False,
                 "hash_stage": hash_stage,
                 "packages": records, "unresolved": unresolved}
    write_json(destination / "inventory.json", inventory)
    (destination / "REVIEW.txt").write_text(
        "Runtime license evidence\n\nThis is not a release clearance or a written source offer.\n\n" +
        "\n".join("- " + line for line in unresolved) + "\n")
    return inventory
