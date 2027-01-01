#!/bin/sh
# Refuse to start a build on a volume that cannot hold it, and refuse to clear a tree another build
# is using.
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
# Two gates wanting the same tree at the same time is normal, so the second one waits for the first
# rather than refusing: a refusal would only mean someone runs it again. The wait is bounded, and
# when it passes this says who holds the tree and stops.
#
# Usage: sh scripts/require-space.sh [need_mb]
set -u
cd "$(dirname "$0")/.." || exit 1
need=${1:-4000}
lock=.gate-lock
wait_seconds=${KOKOFEED_GATE_WAIT_SECONDS:-1800}

free_mb() {
    df -Pm . | awk 'NR == 2 {print $4}'
}

# One writer per tree. The file holds the pid so a wait can say who it is waiting for, and so a lock
# left behind by a killed run can be recognised as stale rather than blocking everything after it.
take_lock() {
    ( set -C; printf '%s\n' "$$" > "$lock" ) 2>/dev/null
}

holder=$(cat "$lock" 2>/dev/null || true)
if [ -n "$holder" ] && ! kill -0 "$holder" 2>/dev/null; then
    echo "space: $lock names pid $holder, which is not running. Taking the tree over."
    rm -f "$lock"
fi

waited=0
while ! take_lock; do
    holder=$(cat "$lock" 2>/dev/null || echo "another run")
    if [ "$waited" -ge "$wait_seconds" ]; then
        echo "space: pid $holder has held this tree for ${wait_seconds}s and has not finished."
        echo "      the volume is contended, so nothing was cleared and nothing was started"
        exit 1
    fi
    if [ "$waited" -eq 0 ]; then
        echo "space: waiting for pid $holder to finish with this tree."
    fi
    sleep 5
    waited=$((waited + 5))
done
trap 'rm -f "$lock"' EXIT INT TERM

now=$(free_mb)
if [ "$now" -ge "$need" ]; then
    exit 0
fi

# target is this repo's own build output and is rebuilt by the build that follows, so it is the
# first thing to give back. Nothing outside this repo is touched.
echo "space: ${now}M free, ${need}M needed. Clearing target and checking again."
if ! rm -rf target; then
    echo "space: target could not be cleared completely, so nothing was started."
    echo "      a partly cleared tree is neither the old build nor a clean one, and the volume is contended"
    exit 1
fi
if [ -e target ]; then
    echo "space: target is still there after clearing it, so nothing was started. The volume is contended."
    exit 1
fi

now=$(free_mb)
if [ "$now" -ge "$need" ]; then
    exit 0
fi

echo "space: ${now}M free after clearing target, ${need}M needed. Not starting the build."
exit 1
