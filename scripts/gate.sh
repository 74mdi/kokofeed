#!/bin/sh
# The gate ci runs, run here, with each step's own status kept.
#
# A step piped into tail reports the pipe's status rather than the command's, so a silent fast run
# looks exactly like a pass. Each step here writes its full output to a file and its own exit code
# to a variable, and the script exits non-zero if any of them failed. The four commands are the four
# ci runs, in the same order, with the same flags, so a local pass means what a remote pass means.
set -u
cd "$(dirname "$0")/.." || exit 1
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
run prose python3 scripts/prose-check.py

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

if [ "$failed" -ne 0 ]; then
    echo "gate red"
    exit 1
fi
echo "gate green ($count test suites)"
