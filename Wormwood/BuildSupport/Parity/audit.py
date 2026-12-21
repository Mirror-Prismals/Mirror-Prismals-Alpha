#!/usr/bin/env python3
"""Inventory Rust platform gates and reject additions not reviewed in the ledger.

This is structural evidence only. Existing gates are migration debt, not approved
exceptions or evidence that a workflow works. No player data is read or changed.
"""
from pathlib import Path
from collections import Counter
import os
import argparse
import hashlib
import json
import re

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
# Walk from the root so a new engine directory is covered on day one.
# Do not descend into generated products, player data or vendored source.
EXCLUDED = {"target", "output", "build", "node_modules", ".git", "third_party",
            "USER", "Saves", "__pycache__"}
# Runtime dispatch is legal only where an adapter is selected. A new file
# under Platform is not automatically trusted. Tests may construct synthetic
# targets but cannot hide gates in a different function in the same file.
ADAPTERS = {
    "Platform/Profile.rs", "Platform/NativeServices.rs", "Platform/Runtime.rs",
    "Platform/WorldLoading.rs", "BaseSystem/LayerOne/NativeInventorySystem.rs",
    "build.rs", "BuildSupport/Parity/shared.rs",
}
SHARED = ("Workstation/", "BaseSystem/LayerFour/", "BaseSystem/LayerFive/",
          "Physics/", "Terrain/", "Vegetation/", "Water/", "Worlds/", "Theatre/")
RUNTIME = re.compile(
    r"\b(?:[A-Za-z_]\w*\s*::\s*)+(?:MacOS|Windows|Linux|Web|Ios|Android)\b"
    r"|\b(?:std\s*::\s*)?env\s*::\s*consts\s*::\s*(?:OS|ARCH|FAMILY)\b"
    r"|\bconsts\s*::\s*(?:OS|ARCH|FAMILY)\b"
    r"|\b(?:platform_profile\s*::\s*)?Target\s*::\s*(?:\{|\*)"
    r"|\b(?:std\s*::\s*)?env\s*::\s*consts\s*::\s*(?:\{|\*)"

)
TEST_BLOCK = re.compile(r"#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]\s*(?:pub(?:\(crate\))?\s+)?mod\s+\w+\s*\{")
START = re.compile(r"#\s*!?\s*\[\s*cfg(?:_attr)?\s*\(|\bcfg\s*!\s*\(")
PLATFORM = re.compile(r"\btarget_(?:os|arch|family|env|vendor)\b|\b(?:unix|windows)\b")
RAW_STRING = re.compile(r'(?:br|r)(#*)"')

def mask_comments(text):
    # Preserve byte/line positions. Strings are retained because cfg values are
    # strings; comment markers within them must not mask executable source.
    chars = list(text)
    i = 0
    while i < len(text):
        raw = RAW_STRING.match(text,i) if text[i] in ('r','b') else None
        if raw:
            end = text.find('"'+raw[1],raw.end())
            i = len(text) if end < 0 else end+1+len(raw[1])
        elif text[i] == '"':
            i += 1
            while i < len(text):
                if text[i] == "\\": i += 2
                elif text[i] == '"': i += 1; break
                else: i += 1
        elif text.startswith("//", i):
            end = text.find("\n", i)
            if end < 0: end = len(text)
            chars[i:end] = " " * (end-i)
            i = end
        elif text.startswith("/*", i):
            start, depth = i, 1
            i += 2
            while i < len(text) and depth:
                if text.startswith("/*", i): depth += 1; i += 2
                elif text.startswith("*/", i): depth -= 1; i += 2
                else: i += 1
            for j in range(start, i):
                if chars[j] != "\n": chars[j] = " "
        else: i += 1
    return "".join(chars)

def lexical_views(text):
    clean = mask_comments(text)
    # Ignore cfg-looking examples in ordinary/raw string literals. Keep the
    # actual cfg argument strings intact for expression normalization below.
    literals = []
    i = 0
    while i < len(clean):
        raw = RAW_STRING.match(clean,i) if clean[i] in ('r','b') else None
        if raw:
            end = clean.find('"'+raw[1],raw.end())
            end = len(clean) if end < 0 else end+1+len(raw[1])
            literals.append((i,end)); i=end
        elif clean[i] == '"':
            start=i; i+=1
            while i<len(clean):
                if clean[i]=='\\': i+=2
                elif clean[i]=='"': i+=1; break
                else: i+=1
            literals.append((start,i))
        else: i+=1
    # Keep literal values for cfg normalization but mask them for token scans.
    chars = list(clean)
    for lo, hi in literals:
        for j in range(lo, min(hi,len(chars))):
            if chars[j] != "\n": chars[j] = " "
    return clean, "".join(chars)

def runtime_gates(tokens):
    end = 0
    for block in TEST_BLOCK.finditer(tokens):
        if block.start() < end: continue
        depth, end = 1, block.end()
        while end < len(tokens) and depth:
            depth += (tokens[end] == "{") - (tokens[end] == "}")
            end += 1
        if depth == 0:
            tokens = tokens[:block.start()] + re.sub(r"[^\n]", " ", tokens[block.start():end]) + tokens[end:]
    for match in RUNTIME.finditer(tokens):
        yield {"line":tokens.count("\n",0,match.start())+1,
               "expression":re.sub(r"\s+","",match.group()), "kind":"runtime"}

def gates(text, runtime=False):
    clean, tokens = lexical_views(text)
    if runtime:
        yield from runtime_gates(tokens)
        # A literal is relevant only as an argument of a real environment
        # lookup. Documentation and embedded examples never trigger this.
        for call in re.finditer(r"\b(?:var|var_os|env\s*!|option_env\s*!)\s*\(",tokens):
            key = re.match(r'\s*"(CARGO_CFG_TARGET_\w+|OSTYPE|OS|TARGET)"',clean[call.end():])
            if key:
                yield {"line":clean.count("\n",0,call.start())+1,
                       "kind":"runtime","expression":key[1]}
    for match in START.finditer(tokens):
        start = match.end()
        depth, i, quoted = 1, start, False
        while i < len(clean) and depth:
            c = clean[i]
            if c == "\\" and quoted: i += 2; continue
            if c == '"': quoted = not quoted
            if not quoted:
                if c == "(": depth += 1
                elif c == ")": depth -= 1
            i += 1
        expression = clean[start:i-1]
        if PLATFORM.search(expression):
            # Whitespace has no semantic significance in cfg expressions.
            yield {"line": clean.count("\n", 0, match.start())+1,
                   "expression": re.sub(r"\s+", "", expression),
                   "kind": "attribute" if match.group().startswith("#") else "expression"}

def inventory(root=ROOT, sources=None):
    result = []
    for base, dirs, names in os.walk(root):
        dirs[:] = sorted(d for d in dirs if d not in EXCLUDED and not d.startswith("."))
        for name in sorted(names):
            path = Path(base)/name
            if path.is_symlink(): continue
            relative = path.relative_to(root).as_posix()
            if sources is not None and (path.suffix in {".rs",".wgsl",".m",".mm",".h",".c",".cpp",".toml",".lock",".mjs"}
                                        or relative.startswith("BuildSupport/Parity/") and path.suffix in {".py",".json"}):
                # Hash bytes and paths, never absolute roots or mtimes. A moved,
                # missing or extra source changes the digest on either host.
                sources[relative] = hashlib.sha256(path.read_bytes()).hexdigest()
            if path.suffix != ".rs": continue
            for gate in gates(path.read_text(encoding="utf-8"),runtime=True):
                result.append({"path": relative, **gate})
    result.sort(key=lambda g:(g["path"],g["line"]))
    return result

def fingerprint(sources):
    data = json.dumps(sources,sort_keys=True,separators=(",",":")).encode()
    return hashlib.sha256(data).hexdigest()

def counts(items):
    return Counter((g["path"],g["kind"],g["expression"]) for g in items)

def additions(items, ledger):
    # A service can have both old debt and individually reviewed symbols.
    known = Counter()
    for row in ledger["gates"]:
        known[row["path"],row["kind"],row["expression"]] += row["count"]
    # An obsolete legacy entry cannot give shared behavior a free pass.
    new = {}
    for key, n in counts(items).items():
        path, kind, expr = key
        if kind == "runtime":
            if path not in ADAPTERS: new[key] = n
        elif kind == "expression" and path.startswith(SHARED):
            new[key] = n
        elif n > known.get(key,0):
            new[key] = n - known.get(key,0)
    return new

def write_report(items, destination, digest):
    groups = {}
    for item in items: groups.setdefault(item["path"].split("/")[0], []).append(item)
    rows = ["# Platform gate inventory", "", f"Engine source SHA-256: `{digest}`", "",
            "Generated structural inventory. Every baseline gate is unreviewed migration debt;",
            "this report does not establish behavior, runtime support, or approved exceptions.", "",
            f"{len(items)} occurrences in {len(set(g['path'] for g in items))} files.", ""]
    rows += ["| Area | cfg attributes | cfg! expressions | Runtime target references |",
             "| --- | ---: | ---: | ---: |"]
    for area, entries in sorted(groups.items()):
        c=Counter(g["kind"] for g in entries)
        rows.append(f"| {area} | {c['attribute']} | {c['expression']} | {c['runtime']} |")
    rows.append("")
    for group, entries in sorted(groups.items()):
        rows += [f"## {group}", ""]
        rows += [f"- `{g['path']}:{g['line']}` — `{g['kind']}: {g['expression']}`" for g in entries]
        rows += [""]
    destination.parent.mkdir(parents=True,exist_ok=True)
    destination.write_text("\n".join(rows),encoding="utf-8")

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--report",type=Path,help="Write a Markdown inventory")
    parser.add_argument("--expect-source",help="Require a matching engine source SHA-256 from the other host")
    args = parser.parse_args()
    sources = {}
    items = inventory(sources=sources)
    digest = fingerprint(sources)
    print(f"Engine source SHA-256 ({len(sources)} files): {digest}")
    if args.expect_source and args.expect_source.lower()!=digest:
        raise SystemExit("Different engine sources. Compare paths and content before comparing QA results.")
    path = HERE/"legacy-gates.json"
    if args.report: write_report(items,args.report,digest)
    ledger=json.loads(path.read_text(encoding="utf-8"))
    reviewed=HERE/"reviewed-service-gates.json"
    if reviewed.exists():
        for row in json.loads(reviewed.read_text(encoding="utf-8"))["gates"]:
            if not row.get("justification","").strip() or row["kind"]=="runtime":
                raise SystemExit(f"Invalid service gate review for {row['path']}")
            ledger["gates"].append(row)
    new = additions(items,ledger)
    if new:
        for (p,k,e),n in sorted(new.items()): print(f"UNREVIEWED +{n}: {p}: {k} {e}")
        raise SystemExit("Platform gates increased. Review the shared behavior/service boundary and update individual ledger entries with justification.")
    runtime=sum(g["kind"]=="runtime" for g in items)
    print(f"Platform gate check: {len(items)-runtime} cfg occurrences, {runtime} adapter references; no unreviewed additions. Existing debt remains.")

if __name__ == "__main__": main()
