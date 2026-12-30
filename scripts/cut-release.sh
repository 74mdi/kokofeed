#!/bin/sh
# Cut a release tag, refusing the one mistake that has already cost a release run: a tag whose
# version has no CHANGELOG section. The release workflow's first step reads that section and exits
# non-zero without it, and a tag cannot be moved or deleted afterwards, so the check belongs here.
set -eu
tag=${1:?usage: cut-release.sh v0.1.21}
case $tag in
    v*) ;;
    *) echo "the tag starts with v, like v0.1.21"; exit 1 ;;
esac
cd "$(dirname "$0")/.."
if ! python3 scripts/release-notes.py "$tag" > /tmp/cut-notes.md; then
    echo "CHANGELOG.md has no section for $tag, so the release run would stop at its first step"
    exit 1
fi
if [ -n "$(git status --porcelain)" ]; then
    echo "the tree has uncommitted changes, so the tag would not name what is here"
    exit 1
fi
git tag -a "$tag" -m "$(head -1 /tmp/cut-notes.md)"
git push origin "$tag"
echo "tagged $tag on $(git rev-parse --short HEAD)"
