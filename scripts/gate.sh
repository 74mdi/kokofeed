#!/bin/sh
# The gate ci runs, run here, with each step's own status kept.
#
# A step piped into tail reports the pipe's status rather than the command's, so a silent fast run
# looks exactly like a pass. Each step here writes its full output to a file and its own exit code
# to a variable, and the script exits non-zero if any of them failed. The four commands are the four
# ci runs, in the same order, with the same flags, so a local pass means what a remote pass means.
# The deny step is the same `cargo deny check` the cargo-deny action runs against this repo's
# deny.toml, with the cargo-deny version written down in PROGRESS.md: a fresh advisory has to go
# red here, not only on a pushed commit.
#
# Known drift risk: this script and .github/workflows/ci.yml are two lists of the same checks, and
# nothing compares them, so a check added to one can be missing from the other and neither says so.
# The Android JVM tests were added to both on 31 December 2026 for that reason. The shape that
# cannot drift is the other way round: ci.yml calls this script, with a flag for the subset each job
# needs, so the list lives here only. Until that is done, a change to either list is a change to
# both.
set -u
cd "$(dirname "$0")/.." || exit 1

# A build on a full volume dies halfway and leaves a half written archive behind, so the space
# check is the first thing here rather than something learned from a failed run.
sh scripts/require-space.sh || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0

failed=0
run() {
    name=$1
    shift
    log="/tmp/kokofeed-gate-$name.log"
    "$@" >"$log" 2>&1
    code=$?
    if [ "$code" -eq 0 ]; then
        echo "ok    $name"
    else
        echo "FAIL  $name (exit $code), output in $log"
        failed=1
    fi
}

run fmt cargo fmt --all --check
run clippy cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
run test cargo test --workspace --all-features --locked
run deny cargo deny check
run prose python3 scripts/prose-check.py

# ci also builds the Android app and runs its JVM tests, and the failure-sentence mapping lives
# only in Kotlin, so a change there can go red on a command the rest of this script never runs.
# The NDK is found rather than assumed: scripts/build-android.sh needs it named, and the version
# installed here is not the one it guesses.
sdk=${ANDROID_HOME:-/opt/android-sdk}
if [ -z "${ANDROID_NDK_HOME:-}" ] && [ -d "$sdk/ndk" ]; then
    newest=$(ls "$sdk/ndk" 2>/dev/null | sort -V | tail -1)
    if [ -n "$newest" ]; then
        ANDROID_NDK_HOME="$sdk/ndk/$newest"
        export ANDROID_NDK_HOME
    fi
fi
run android sh -c 'cd android && gradle --no-daemon :app:assembleDebug :app:testDebugUnitTest'

# A test step that ran nothing is not a pass, and this is the hole that let a silent run through
# once already: the summary lines are what prove the tests actually executed.
count=$(grep -c "^test result:" /tmp/kokofeed-gate-test.log 2>/dev/null) || true
count=${count:-0}
if [ "$count" -eq 0 ]; then
    echo "FAIL  test ran no suites, so it proves nothing"
    failed=1
fi
if grep -q "^test result: FAILED" /tmp/kokofeed-gate-test.log 2>/dev/null; then
    echo "FAIL  test reported a failed suite"
    failed=1
fi

# The release workflow's first step is scripts/release-notes.py against the tag being cut, and it
# is not one of the commands ci runs, so a tag could be cut without a section and the release died
# at that step instead of here. The newest section is the one the next tag will ask for.
newest=$(sed -n 's/^## \([0-9][0-9.]*\)$/\1/p' CHANGELOG.md | head -1)
if [ -z "$newest" ]; then
    echo "FAIL  CHANGELOG.md has no version section"
    failed=1
elif python3 scripts/release-notes.py "v$newest" > /tmp/kokofeed-gate-notes.log 2>&1; then
    echo "ok    notes ($newest)"
else
    echo "FAIL  the newest CHANGELOG section ($newest) does not print, output in /tmp/kokofeed-gate-notes.log"
    failed=1
fi

if [ "$failed" -ne 0 ]; then
    echo "gate red"
    exit 1
fi
echo "gate green ($count test suites)"
