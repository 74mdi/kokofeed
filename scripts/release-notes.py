#!/usr/bin/env python3
"""Print the CHANGELOG section for a tag, for the release page. Usage: release-notes.py v0.1.0"""
import re
import sys


def section(changelog: str, version: str) -> str:
    pattern = re.compile(r"^## " + re.escape(version) + r"\b.*?$", re.M)
    start = pattern.search(changelog)
    if not start:
        raise SystemExit(f"CHANGELOG.md has no section for {version}")
    rest = changelog[start.end():]
    end = re.search(r"^## ", rest, re.M)
    body = rest[: end.start()] if end else rest
    return body.strip()


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: release-notes.py TAG")
    tag = sys.argv[1].removeprefix("v")
    with open("CHANGELOG.md", encoding="utf-8") as f:
        text = section(f.read(), tag)
    if not text:
        raise SystemExit(f"the CHANGELOG section for {tag} is empty")
    print(text)
