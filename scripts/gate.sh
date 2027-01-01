#!/bin/sh
# The gate ci runs, run here, with each step's own status kept.
#
# A step piped into tail reports the pipe's status rather than the command's, so a silent fast run
# looks exactly like a pass. Each step here writes its full output to a file and its own exit code
# to a variable, and the script exits non-zero if any of them failed.
#
# The list of checks lives here and nowhere else. ci.yml calls this script with --only <name> for
# the subset each job needs, so a check cannot exist on one side and not the other: a name ci asks
# for that this script does not define is refused here and in the full run, and a name this script
# defines that ci never asks for is run by the job that calls the script with no flag at all. With
# no flag every step runs, in this order, and that run is the authority.
#
# The deny step is the same `cargo deny check` the cargo-deny action runs against this repo's
# deny.toml, with the cargo-deny version written down in PROGRESS.md: a fresh advisory has to go
# red here, not only on a pushed commit.
set -u
cd "$(dirname "$0")/.." || exit 1

steps="fmt clippy test wasm deny prose metadata android-theme theme-tokens android notes"

only=""
while [ $# -gt 0 ]; do
    case "$1" in
        --only)
            if [ $# -lt 2 ]; then
                echo "--only needs a step name, see --list"
                exit 2
            fi
            only=$2
            shift 2
            ;;
        --list)
            echo "$steps"
            exit 0
            ;;
        *)
            echo "unknown argument: $1, see --list"
            exit 2
            ;;
    esac
done

if [ -n "$only" ]; then
    known=0
    for s in $steps; do
        if [ "$s" = "$only" ]; then
            known=1
        fi
    done
    if [ "$known" -ne 1 ]; then
        echo "no step named $only, see --list"
        exit 2
    fi
fi

# A build on a full volume dies halfway and leaves a half written archive behind, so the space
# check is the first thing here rather than something learned from a failed run.
sh scripts/require-space.sh || exit 1

export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0

failed=0
count=0
run() {
    name=$1
    shift
    log="/tmp/kokofeed-gate-$name.log"
    "$@" >"$log" 2>&1
    code=$?
    if [ "$code" -eq 0 ]; then
        echo "ok    $name ($(df -Pm . | awk 'NR == 2 {print $4}')M free)"
    else
        echo "FAIL  $name (exit $code), output in $log"
        failed=1
    fi
}

# A step runs when no name was asked for, or when it is the name that was asked for.
wanted() {
    [ -z "$only" ] || [ "$only" = "$1" ]
}

if wanted fmt; then
    run fmt cargo fmt --all --check
fi

if wanted clippy; then
    run clippy cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
fi

if wanted test; then
    run test cargo test --workspace --all-features --locked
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
fi

# The protocol crates have to build for the browser, and that break is invisible to a check that
# only builds the host target. It happened once: a crate that pulled a platform verifier in compiled
# everywhere except wasm32, and ci caught it on a pushed commit.
if wanted wasm; then
    run wasm cargo check --locked --target wasm32-unknown-unknown -p kokofeed-model -p kokofeed-design -p kokofeed-http -p kokofeed-atproto -p kokofeed-mastodon -p kokofeed-core
fi

if wanted deny; then
    run deny cargo deny check
fi

if wanted prose; then
    run prose python3 scripts/prose-check.py
fi

if wanted metadata; then
    run metadata python3 scripts/check-metadata.py
fi

if wanted android-theme; then
    run android-theme python3 scripts/check-android-theme.py
fi

if wanted theme-tokens; then
    run theme-tokens python3 scripts/check-theme-tokens.py
fi

# ci also builds the Android app and runs its JVM tests, and the failure-sentence mapping lives
# only in Kotlin, so a change there can go red on a command the rest of this script never runs.
# The NDK is found rather than assumed: scripts/build-android.sh needs it named, and the version
# installed here is not the one it guesses.
# The android step builds the FFI for two Android targets of its own and never reads the host build,
# so the artifacts the earlier steps left are given back before it starts. They are the difference
# between a gate that fits on this volume and one that stops at the last step: measured on 1 January
# 2027, test and wasm left about 2.6G of host artifacts, and android then wanted 3072M of its own.
if wanted android; then
    rm -rf target/debug target/wasm32-unknown-unknown
fi

# The android step writes the native libraries for two architectures and the app on top of target,
# and on a shared volume that is where a gate dies: gradle reaches scripts/build-android.sh, that
# script refuses for room, and the run reads as a failure of the tree. The check is here instead, so
# the line carries both numbers and says which of the two it is.
free_mb() {
    df -Pm . | awk 'NR == 2 {print $4}'
}
android_need=${KOKOFEED_ANDROID_NEED_MB:-3072}
if wanted android && [ "$(free_mb)" -lt "$android_need" ]; then
    echo "FAIL  android needs ${android_need}M free and $(free_mb)M is free, so it was not started."
    echo "      this is the volume rather than the tree: free space and run the gate again"
    failed=1
elif wanted android; then
    sdk=${ANDROID_HOME:-/opt/android-sdk}
    if [ -z "${ANDROID_NDK_HOME:-}" ] && [ -d "$sdk/ndk" ]; then
        newest=$(ls "$sdk/ndk" 2>/dev/null | sort -V | tail -1)
        if [ -n "$newest" ]; then
            ANDROID_NDK_HOME="$sdk/ndk/$newest"
            export ANDROID_NDK_HOME
        fi
    fi
    # The native library is built here too, not assumed to be there: ci builds it before its
    # gradle step, and a gate that skips it can pass on a native build older than the tree.
    run android sh -c 'sh scripts/build-android.sh && cd android && gradle --no-daemon :app:assembleDebug :app:testDebugUnitTest'
fi

# The release workflow's first step is scripts/release-notes.py against the tag being cut, and it
# is not one of the commands ci runs, so a tag could be cut without a section and the release died
# at that step instead of here. The newest section is the one the next tag will ask for.
if wanted notes; then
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
fi

# Every name ci asks this script for has to be a name this script defines, or the job is running
# nothing and saying it passed. This is the half of the drift that can be checked here.
if [ -z "$only" ]; then
    for n in $(sed -n 's/.*gate\.sh --only \([a-z-]*\).*/\1/p' .github/workflows/ci.yml | sort -u); do
        known=0
        for s in $steps; do
            if [ "$s" = "$n" ]; then
                known=1
            fi
        done
        if [ "$known" -ne 1 ]; then
            echo "FAIL  ci.yml asks for step '$n' and this script does not define it"
            failed=1
        fi
    done
fi

if [ "$failed" -ne 0 ]; then
    echo "gate red"
    exit 1
fi
if [ -n "$only" ]; then
    echo "gate green ($only)"
else
    echo "gate green ($count test suites)"
fi
