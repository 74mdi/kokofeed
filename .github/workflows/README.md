# Two gates, on purpose

`ci.yml` is the gate for merging. Every push to `main` and every pull request
runs it: rust, web, site, secrets, deny and android. Green there means the change
is safe to build on.

The iOS build is not in it. macOS runners on this plan are scarce and are often
cancelled before a single step runs. On 2026-12-28 the job was given a runner,
ran nothing for fifteen minutes and was cancelled, which turned the run red while
every code job had passed.

It still has to pass before anything ships. `ios.yml` runs on its own for pushes
and pull requests so its result stays visible, and `release.yml` calls it and
waits for it before the job that publishes.

## The second ask for a runner

`ios.yml` asks for a macOS runner, and if that job does not succeed it asks once more, in a
second job that only exists for that case. A job that never gets a runner is cancelled, which
marks a run failed without saying anything about the code; asking twice costs a minute and fixes
that. The first job is allowed to fail, the second decides, and when the first one builds there is
no second job at all, so one good build is the whole run.

A first attempt at this used a matrix of two attempts with the first allowed to fail. It read a
successful build as a failure, because the second attempt was cancelled after the first succeeded
and a cancelled job fails the run. Checked on 4c90bc5: build succeeded, second attempt skipped,
run green.

The second version gated the retry on `needs.build.result`, which is the result after
`continue-on-error`, so a cancelled first attempt looked like a success and the retry never
ran (6b52caa: build cancelled, second attempt skipped, run red). It now tests
`needs.build.outcome`, the job's own result, with `always()`.

## Runs that cancelled each other

The concurrency group is per ref with `cancel-in-progress: false`. It was `true`, and every push to
`main` cancelled the iOS run for the commit before it, so a green on the newest commit said nothing
about the one it replaced. On 2026-12-29 that is what happened to 9af7aab and 1663551, and on
9512e30 the first build passed while the second attempt was cancelled, which turned a run that had
built the app into a red one. With it false the running build finishes and only the newest waiting
run survives, so a push that lands mid-build replaces the waiting run rather than the running one.

## Which runs exist at all

`ios.yml` runs on a tag, on demand, and when `release.yml` calls it. It used to run on every push
to `main` as well, and with a group per ref GitHub dropped a waiting run as soon as the next commit
queued, so on 2026-12-29 two commits landed two seconds apart and the first produced no iOS result
at all. Nothing was learned from those runs either: what the job builds is a simulator app with
signing off, which nobody can install. A tag still gets its own run, keyed to its own ref, and that
is the run that matters.

## Which macOS label

`macos-15`, asked for by name, not `macos-latest`. On this account `macos-13` is retired and a job
that asks for it queues with no runner ever assigned, `macos-14` cancels a second after it starts,
and `macos-15` runs. `macos-latest` resolved to one of the first two, which is how three releases
went out with no iOS binary and a macOS desktop job that vanished. A probe on 2026-12-29 confirmed
the three outcomes.
