#!/usr/bin/env python3
"""Fail if the folder that becomes a release has anything in it that is not a release file.

A deploy step once unzipped a bundle inside this folder and the release then tried to upload a
directory. This check makes that fail on the machine that wrote it, not on a tag at midnight.
"""
import os
import re
import sys

ALLOWED = re.compile(r"^(kokofeed-.+\.(zip|tar\.gz|apk)|SHA256SUMS)$")


def main() -> int:
    if len(sys.argv) != 2:
        raise SystemExit("usage: check-release-assets.py DIR")
    folder = sys.argv[1]
    if not os.path.isdir(folder):
        raise SystemExit(f"{folder} is not a folder")
    bad = []
    for name in sorted(os.listdir(folder)):
        path = os.path.join(folder, name)
        if not os.path.isfile(path):
            bad.append(f"{name}: not a file")
        elif not ALLOWED.match(name):
            bad.append(f"{name}: not a release file name")
    for entry in bad:
        print(entry)
    if bad:
        print(f"{len(bad)} entries in {folder} would not belong in a release", file=sys.stderr)
        return 1
    print(f"{folder} holds only release files: {', '.join(sorted(os.listdir(folder))) or 'nothing'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
