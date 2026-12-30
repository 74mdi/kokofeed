#!/usr/bin/env bash
# Keep the release page's macOS sentence in step with the release's own asset list.
#
# A page that says nothing about a missing macOS build claims nothing is missing, and a page that
# still says it is missing while the asset is on it is just as wrong. Both sentences are generated
# here from one list - present means the joined line, absent means the pending line - so the page
# cannot be silent by accident and cannot disagree with its own assets.
#
# Every job that can change the answer calls this instead of writing its own sentence, so a rerun
# cannot leave two sentences behind.
#
# Usage: scripts/release-macos-line.sh [--dry-run] TAG (needs GH_TOKEN and GITHUB_REPOSITORY)
set -uo pipefail

tag=${1:-}
dry=0
if [ "$tag" = "--dry-run" ]; then dry=1; tag=${2:-}; fi
[ -n "$tag" ] || { echo "usage: $0 [--dry-run] TAG" >&2; exit 2; }
repo=${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is not set}

PENDING='The macOS arm64 build is not in this release: no runner was handed out for it.'
JOINED='The macOS arm64 build joined this release at '

assets=$(gh release view "$tag" --repo "$repo" --json assets --jq '[.assets[].name] | join(",")') || exit 1
case "$assets" in
  *macos-arm64*) have=1 ;;
  *) have=0 ;;
esac

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
gh release view "$tag" --repo "$repo" --json body -q .body > "$work/body.md"

# Keep an existing joined line so its date survives a rerun; drop both markers before deciding.
kept=$(grep -F "$JOINED" "$work/body.md" || true)
grep -vF "$JOINED" "$work/body.md" | grep -vF "$PENDING" > "$work/clean.md" || true

if [ "$have" = "1" ]; then
  if [ -n "$kept" ]; then
    line=$(printf '%s\n' "$kept" | head -1)
  else
    line="${JOINED}$(date -u '+%Y-%m-%d')."
  fi
else
  line="$PENDING"
fi

printf '\n%s\n' "$line" >> "$work/clean.md"
if [ "$dry" = "1" ]; then
  echo "would set the macOS line on $tag to: $line"
  exit 0
fi
gh release edit "$tag" --repo "$repo" --notes-file "$work/clean.md" > /dev/null
echo "$tag: macOS line set to: $line"
