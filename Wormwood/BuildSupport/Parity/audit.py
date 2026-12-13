#!/usr/bin/env python3
"""Inventory Rust platform gates and reject additions not reviewed in the ledger.

This is structural evidence only. Existing gates are migration debt, not approved
exceptions or evidence that a workflow works. No player data is read or changed.
"""
from pathlib import Path
from collections import Counter
import argparse
import json
import re

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
SOURCE_DIRS = ("BaseSystem", "Workstation", "Render", "Audio", "Platform", "Host", "Modding", "Worlds", "Phone", "Theatre")
EXCLUDED = {"target", "output", "node_modules", ".git", "third_party", "Vst2Compat"}
START = re.compile(r"#\s*\[\s*cfg(?:_attr)?\s*\(|\bcfg!\s*\(")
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

def gates(text):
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
    for match in START.finditer(clean):
        if any(lo <= match.start() < hi for lo,hi in literals): continue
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

def inventory(root=ROOT):
    files = [p for folder in SOURCE_DIRS for p in (root/folder).rglob("*.rs")
             if not EXCLUDED.intersection(p.relative_to(root).parts)]
    files += [root/name for name in ("lib.rs", "main.rs", "build.rs") if (root/name).exists()]
    result = []
    for path in sorted(set(files)):
        for gate in gates(path.read_text()):
            result.append({"path": path.relative_to(root).as_posix(), **gate})
    return result

def counts(items):
    return Counter((g["path"],g["kind"],g["expression"]) for g in items)

def additions(items, ledger):
    known = {(r["path"],r["kind"],r["expression"]):r["count"] for r in ledger["gates"]}
    return {key: n-known.get(key,0) for key,n in counts(items).items() if n>known.get(key,0)}

def write_report(items, destination):
    groups = {}
    for item in items: groups.setdefault(item["path"].split("/")[0], []).append(item)
    rows = ["# Platform gate inventory", "",
            "Generated structural inventory. Every baseline gate is unreviewed migration debt;",
            "this report does not establish behavior, runtime support, or approved exceptions.", "",
            f"{len(items)} occurrences in {len(set(g['path'] for g in items))} files.", ""]
    for group, entries in sorted(groups.items()):
        rows += [f"## {group}", ""]
        rows += [f"- `{g['path']}:{g['line']}` — `{g['kind']}: {g['expression']}`" for g in entries]
        rows += [""]
    destination.parent.mkdir(parents=True,exist_ok=True)
    destination.write_text("\n".join(rows))

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--report",type=Path,help="Write a Markdown inventory")
    args = parser.parse_args()
    items = inventory()
    path = HERE/"legacy-gates.json"
    if args.report: write_report(items,args.report)
    ledger=json.loads(path.read_text())
    reviewed=HERE/"reviewed-service-gates.json"
    if reviewed.exists(): ledger["gates"].extend(json.loads(reviewed.read_text())["gates"])
    new = additions(items,ledger)
    if new:
        for (p,k,e),n in sorted(new.items()): print(f"UNREVIEWED +{n}: {p}: {k} {e}")
        raise SystemExit("Platform gates increased. Review the shared behavior/service boundary and update individual ledger entries with justification.")
    print(f"Platform gate check: {len(items)} occurrences; no unreviewed additions. Existing debt remains.")

if __name__ == "__main__": main()
