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
