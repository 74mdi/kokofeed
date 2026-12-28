#!/usr/bin/env python3
"""Every colour the design system defines has to be drawn by a client, or it is a lie.

A token that no client reads looks like part of the design system and is not: mentions once sat in
the tokens file with their own colour while the web painted them in the accent. Defining a variable
does not count as using it, so this looks for reads outside the files that define the tokens, in
`var(--name)` for the web and in field reads for the Rust clients.
"""
import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
# Tokens that are defined on purpose and drawn by nothing yet, each with the reason. Anything else
# that goes unused fails, so a new dead token cannot arrive quietly.
KNOWN_UNUSED = {
    "scrim": "no client draws an overlay yet",
}
# Files that define the tokens rather than use them.
DEFINITIONS = {"web/src/theme.css", "kokofeed-design/src/preset.rs", "kokofeed-design/src/schema.rs"}


def kebab(name: str) -> str:
    return re.sub(r"(?<!^)(?=[A-Z])", "-", name).lower()


def sources(*folders, suffixes):
    for folder in folders:
        for path in sorted((ROOT / folder).rglob("*")):
            if path.suffix not in suffixes or not path.is_file():
                continue
            if str(path.relative_to(ROOT)) in DEFINITIONS:
                continue
            yield path


def main() -> int:
    tokens = json.loads((ROOT / "design/tokens.json").read_text())
    colours = sorted(tokens["themes"]["dark"].keys())

    web = {p: p.read_text(errors="ignore") for p in sources("web/src", suffixes={".css", ".svelte", ".ts"})}
    rust = {p: p.read_text(errors="ignore") for p in sources("kokofeed-client", suffixes={".rs"})}

    unused = []
    for colour in colours:
        var = f"var(--{kebab(colour)})"
        field = f".{colour}"
        drawn_by_web = any(var in text for text in web.values())
        drawn_by_rust = any(re.search(re.escape(field) + r"\b", text) for text in rust.values())
        if not (drawn_by_web or drawn_by_rust):
            unused.append(colour)

    for colour, reason in sorted(KNOWN_UNUSED.items()):
        print(f"{colour}: not drawn yet, on purpose ({reason})")
    unexpected = [colour for colour in unused if colour not in KNOWN_UNUSED]
    if unexpected:
        for colour in unexpected:
            print(f"{colour}: no client draws it")
        print(f"{len(unexpected)} colour tokens are defined and never drawn", file=sys.stderr)
        return 1
    print(f"{len(colours) - len(KNOWN_UNUSED)} colour tokens are drawn by a client")
    return 0


if __name__ == "__main__":
    sys.exit(main())
