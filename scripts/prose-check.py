#!/usr/bin/env python3
"""Fail on writing habits the project rules out: em dashes, stock AI words and staged phrases.

Checks tracked text files (docs, comments, UI copy). Based on the humanizer and anti-slop rule sets.
"""
import re
import subprocess
import sys

SKIP = re.compile(r"(\.lock|package-lock\.json|\.png|\.woff2?|\.ttf|fixtures/|prose-check\.py|LICENSE|\.gitleaks\.toml)$")
TELLS = [
    (re.compile("\u2014"), "em dash"),
    (re.compile(r"\b(delve|seamless(ly)?|leverag(e|es|ed|ing)|pivotal|tapestry|game[- ]?chang(er|ing))\b", re.I), "stock AI word"),
    (re.compile(r"\bnot (just|only|merely)\b.{0,60}\bbut\b", re.I), "not X but Y"),
    (re.compile(r"let that sink in|here'?s the thing|at its core|let'?s dive in", re.I), "staged phrase"),
    (re.compile(r"^\s*(//|#)\s*(Step \d|=+\s*$|-{4,}|End of |Main logic|Helper function)", re.I), "decorative comment"),
]


def main() -> int:
    files = subprocess.run(["git", "ls-files"], capture_output=True, text=True, check=True).stdout.split()
    bad = 0
    for path in files:
        if SKIP.search(path):
            continue
        try:
            lines = open(path, encoding="utf-8").read().splitlines()
        except (UnicodeDecodeError, IsADirectoryError):
            continue
        for number, line in enumerate(lines, 1):
            for pattern, name in TELLS:
                if pattern.search(line):
                    print(f"{path}:{number}: {name}")
                    bad += 1
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
