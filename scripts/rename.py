#!/usr/bin/env python3
"""Rename the project in one pass.

Usage: scripts/rename.py NewName [--dry-run]

Reads brand.json, replaces the old name and slug in every tracked text file
and renames tracked paths that contain the old slug. Commit the result.
"""
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def tracked():
    out = subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, check=True, capture_output=True).stdout
    return [p for p in out.decode().split("\0") if p]


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    dry = "--dry-run" in sys.argv
    if len(args) != 1 or not args[0].isalnum():
        sys.exit("usage: rename.py NewName [--dry-run]  (letters and digits only)")
    brand = json.loads((ROOT / "brand.json").read_text())
    old_name, old_slug = brand["name"], brand["slug"]
    new_name, new_slug = args[0], args[0].lower()
    changed = 0
    for rel in tracked():
        path = ROOT / rel
        try:
            text = path.read_text()
        except (UnicodeDecodeError, OSError):
            continue
        new = text.replace(old_name, new_name).replace(old_slug, new_slug)
        if new != text:
            changed += 1
            print("edit", rel)
            if not dry:
                path.write_text(new)
    moves = [(r, r.replace(old_slug, new_slug)) for r in tracked() if old_slug in r]
    for src, dst in sorted(moves, key=lambda m: -m[0].count("/")):
        print("move", src, "->", dst)
        if not dry:
            (ROOT / dst).parent.mkdir(parents=True, exist_ok=True)
            subprocess.run(["git", "mv", src, dst], cwd=ROOT, check=True)
    print(f"{changed} files edited, {len(moves)} paths moved" + (" (dry run)" if dry else ""))


main()
