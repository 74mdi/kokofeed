#!/usr/bin/env python3
"""Say what the iOS run for a tag did, using only what that run's own job list shows.

The release page has said the iOS build never ran while it had, twice: once because it read the
wrong job (v0.1.17) and once because the run was still going when the page was written (v0.1.24,
whose build passed twenty minutes after the page went out saying it was pending with no date). A
page cannot know what has not happened yet, so a run still going has its own sentence, and a runner
that never came is described with the waits GitHub recorded rather than a number typed in here.

Reads a run's jobs JSON on stdin (gh api repos/OWNER/REPO/actions/runs/ID/jobs) and prints one
markdown bullet for the release notes.
"""
import json
import sys
from datetime import datetime

PREFIX = "- **No iOS binary is published.**"
CAVEAT = (
    " Even a passing build produces nothing installable, only a simulator build with signing off, "
    "because this repository holds no Apple certificate or provisioning profile."
)


def minutes_between(started, done):
    """Whole minutes between two ISO timestamps, or None when either is missing or unreadable."""
    if not started or not done:
        return None
    try:
        first = datetime.fromisoformat(started.replace("Z", "+00:00"))
        last = datetime.fromisoformat(done.replace("Z", "+00:00"))
    except ValueError:
        return None
    # Rounded rather than floored: 21 minutes 54 seconds is the wait a person would call 22.
    return round((last - first).total_seconds() / 60)


def waited_without_runner(job):
    """Minutes this job waited before GitHub gave up on it, or None when it was given a runner."""
    if job.get("runner_id"):
        return None
    return minutes_between(job.get("started_at"), job.get("completed_at"))


def build_jobs(jobs):
    return [
        job
        for job in jobs
        if job.get("name", "").startswith("build") and "verdict" not in job.get("name", "")
    ]


def sentence(jobs, run_url):
    """The bullet for a run whose build has not been reported as a pass by the caller."""
    builds = build_jobs(jobs)
    if not builds:
        return f"{PREFIX} The ios run for this tag ({run_url}) recorded no build job.{CAVEAT}"
    if any(job.get("conclusion") == "success" for job in builds):
        return (
            f"{PREFIX} The iOS run for this tag ({run_url}) built the app, installed it in a "
            "simulator and photographed it running, and passed. What that run produces is a "
            "simulator build with signing off, so there is still no file a phone can install."
        )
    if any(job.get("conclusion") == "failure" for job in builds):
        return (
            f"{PREFIX} The iOS run for this tag ({run_url}) ran and failed, so the iOS build of "
            f"this tag is broken rather than unlucky in the queue.{CAVEAT}"
        )
    waits = [wait for wait in (waited_without_runner(job) for job in builds) if wait is not None]
    if any(job.get("status") != "completed" for job in builds):
        so_far = ""
        if waits:
            so_far = (
                f" GitHub had not granted it a macOS runner in the first {max(waits)} minutes."
            )
        return (
            f"{PREFIX} The iOS run for this tag ({run_url}) was still going when this page was "
            f"written, so this page says nothing about the build.{so_far} What it did is on that "
            f"run.{CAVEAT}"
        )
    if waits:
        counted = [str(wait) for wait in waits]
        spans = counted[0] if len(counted) == 1 else " and ".join([", ".join(counted[:-1]), counted[-1]])
        jobs_word = "its build job" if len(waits) == 1 else "each of its build jobs"
        return (
            f"{PREFIX} No macOS runner was granted for the iOS run of this tag ({run_url}): GitHub "
            f"abandoned {jobs_word} after waiting {spans} minutes without granting one. Some macOS "
            "jobs on this account are granted and some are not, and the same happens to other "
            f"repositories on it, so this is the runner queue rather than anything in the code.{CAVEAT}"
        )
    return (
        f"{PREFIX} The iOS run for this tag ({run_url}) finished without a build that passed, "
        f"failed or waited for a runner, so this page says nothing about the iOS build.{CAVEAT}"
    )


FIXTURES = [
    (
        "a run whose second attempt passed",
        [
            {"name": "build", "status": "completed", "conclusion": "cancelled", "runner_id": 0,
             "started_at": "2026-12-31T12:36:10Z", "completed_at": "2026-12-31T12:58:04Z"},
            {"name": "build (second attempt)", "status": "completed", "conclusion": "success",
             "runner_id": 1000027225, "started_at": "2026-12-31T13:11:13Z",
             "completed_at": "2026-12-31T13:18:19Z"},
        ],
        "and passed",
    ),
    (
        "a run still going",
        [
            {"name": "build", "status": "completed", "conclusion": "cancelled", "runner_id": 0,
             "started_at": "2026-12-31T12:36:10Z", "completed_at": "2026-12-31T12:58:04Z"},
            {"name": "build (second attempt)", "status": "in_progress", "conclusion": None,
             "runner_id": None, "started_at": "2026-12-31T13:47:51Z", "completed_at": None},
        ],
        "was still going when this page was written",
    ),
    (
        "a run that never got a runner",
        [
            {"name": "build", "status": "completed", "conclusion": "cancelled", "runner_id": 0,
             "started_at": "2026-12-31T12:36:10Z", "completed_at": "2026-12-31T12:58:04Z"},
            {"name": "build (second attempt)", "status": "completed", "conclusion": "cancelled",
             "runner_id": 0, "started_at": "2026-12-31T12:36:10Z",
             "completed_at": "2026-12-31T13:39:02Z"},
        ],
        "after waiting 22 and 63 minutes without granting one",
    ),
    (
        "a build that ran and failed",
        [
            {"name": "build", "status": "completed", "conclusion": "failure", "runner_id": 7,
             "started_at": "2026-12-31T12:36:10Z", "completed_at": "2026-12-31T12:50:00Z"},
        ],
        "ran and failed",
    ),
]


def self_test():
    failures = 0
    for label, jobs, wanted in FIXTURES:
        got = sentence(jobs, "https://example.invalid/run")
        if wanted not in got:
            failures += 1
            print(f"FAIL  {label}: wanted {wanted!r} in {got!r}")
        else:
            print(f"ok    {label}")
    return 1 if failures else 0


def main(argv):
    if "--self-test" in argv:
        return self_test()
    run_url = "the run"
    for index, value in enumerate(argv):
        if value == "--run-url" and index + 1 < len(argv):
            run_url = argv[index + 1]
    try:
        jobs = json.load(sys.stdin).get("jobs", [])
    except (json.JSONDecodeError, AttributeError) as error:
        print(f"the run's jobs could not be read: {error}", file=sys.stderr)
        return 2
    print(sentence(jobs, run_url))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
