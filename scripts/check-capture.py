#!/usr/bin/env python3
"""Check that a screenshot path has not shifted its colours, against blocks of known value.

A capture pipeline that reads pixel words in the wrong byte order produces frames that look right and
describe the wrong colours, which is worse than no frame. This reads the blocks that
scripts/capture-known.mjs drew and refuses anything that does not match, so a colour claim can be
made from a frame that has been checked rather than from one that merely looked plausible.

Usage: check-capture.py IMAGE
"""
import sys

try:
    from PIL import Image
except ImportError:  # pragma: no cover - this script runs where Pillow is installed
    print("this check needs Pillow, so it cannot say anything about this image", file=sys.stderr)
    raise SystemExit(2)

BLOCKS = [
    ("#000000", (0, 0, 0)),
    ("#ffffff", (255, 255, 255)),
    ("#ff0000", (255, 0, 0)),
    ("#00ff00", (0, 255, 0)),
    ("#0000ff", (0, 0, 255)),
    ("#123456", (18, 52, 86)),
    ("#c8c8ff", (200, 200, 255)),
]


def main() -> int:
    if len(sys.argv) != 2:
        raise SystemExit("usage: check-capture.py IMAGE")
    image = Image.open(sys.argv[1]).convert("RGB")
    if image.size != (800, 400):
        print(f"{sys.argv[1]} is {image.size[0]}x{image.size[1]}, expected 800x400", file=sys.stderr)
        return 1
    bad = 0
    for i, (hex_value, want) in enumerate(BLOCKS):
        x = (i % 4) * 200 + 100
        y = (i // 4) * 200 + 100
        got = image.getpixel((x, y))
        if got != want:
            bad += 1
            print(f"{hex_value}: expected {want}, got {got}")
    if bad:
        print(f"{bad} blocks do not match, so this capture path cannot be trusted for colour", file=sys.stderr)
        return 1
    print(f"{sys.argv[1]}: all {len(BLOCKS)} known colours read back correctly")
    return 0


if __name__ == "__main__":
    sys.exit(main())
