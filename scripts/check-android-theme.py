#!/usr/bin/env python3
"""Checks that the Android appearance file still matches design/tokens.json.

The Android app cannot read the tokens file at runtime, so its four palettes, the accent presets
and the corner shapes are written out in Kotlin. This keeps them from drifting.
"""

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TOKENS = ROOT / "design" / "tokens.json"
APPEARANCE = ROOT / "android/app/src/main/java/dev/pages/kokofeed/Appearance.kt"

FIELDS = {
    "bg": "bg",
    "surface": "surface",
    "surface2": "surface2",
    "ink": "ink",
    "ink2": "ink2",
    "line": "line",
    "accent": "accent",
}


def argb(hex_colour: str) -> str:
    """A tokens colour as the 0xAARRGGBB digits Kotlin writes."""
    value = hex_colour.lstrip("#")
    if len(value) == 6:
        return "FF" + value.upper()
    if len(value) == 8:
        red, green, blue, alpha = value[0:2], value[2:4], value[4:6], value[6:8]
        return (alpha + red + green + blue).upper()
    raise ValueError(f"unexpected colour {hex_colour}")


def main() -> int:
    tokens = json.loads(TOKENS.read_text())
    source = APPEARANCE.read_text()
    problems = []

    for name, palette in tokens["themes"].items():
        block = re.search(rf'"{name}" to Palette\((.*?)\n    \),', source, re.S)
        if not block:
            problems.append(f"the {name} preset is missing")
            continue
        body = block.group(1)
        for field, token in FIELDS.items():
            want = f"{field} = Color(0x{argb(palette[token])})"
            if want not in body:
                problems.append(f"{name}: expected {want}")

    for name, colour in tokens["accents"].items():
        want = f'"{name}" to "{colour.lower()}"'
        if want not in source:
            problems.append(f"accent {name}: expected {want}")

    for name, radii in tokens["shapes"].items():
        want = f'"{name}" to listOf({radii["sm"]}, {radii["md"]}, {radii["lg"]}, {radii["row"]})'
        if want not in source:
            problems.append(f"shape {name}: expected {want}")

    if problems:
        for problem in problems:
            print(problem, file=sys.stderr)
        return 1
    print("Android appearance matches design/tokens.json")
    return 0


if __name__ == "__main__":
    sys.exit(main())
