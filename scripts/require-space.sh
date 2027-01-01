#!/bin/sh
# Refuse to start a build on a volume that cannot hold it.
#
# A gate that begins with a few hundred megabytes free and dies writing an archive does not fail
# cleanly: it leaves a half written file behind, takes minutes to get there, and reports the volume
# rather than the code, so the run has to be thrown away and started again. The check belongs before
# the first compile, not after the first error.
#
# The number is what a cold build of this workspace writes, measured rather than guessed: target
# reached 2.3G with the workspace test build alone, and the Android step adds the release libraries
# for two architectures on top of that. The margin is for another project on the same volume growing
# while this one builds.
#
# Usage: sh scripts/require-space.sh [need_mb]
set -u
cd "$(dirname "$0")/.." || exit 1
need=${1:-4000}

free_mb() {
    df -Pm . | awk 'NR == 2 {print $4}'
}

now=$(free_mb)
if [ "$now" -ge "$need" ]; then
    exit 0
fi

# target is this repo's own build output and is rebuilt by the build that follows, so it is the
# first thing to give back. Nothing outside this repo is touched.
echo "space: ${now}M free, ${need}M needed. Clearing target and checking again."
rm -rf target

now=$(free_mb)
if [ "$now" -ge "$need" ]; then
    exit 0
fi

echo "space: ${now}M free after clearing target, ${need}M needed. Not starting the build."
exit 1
