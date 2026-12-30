#!/usr/bin/env bash
# One delayed second attempt at the macOS pair for a tag whose tag run could not get a runner.
#
# The tag run asks for one attempt itself (the macos-retry job in release.yml). When that attempt is
# refused as well nothing else happens, and the release keeps the gap. This is the single second
# attempt, an hour or so after the release published, and it asks only once per tag: the number of
# macos attempts that already exist for the tag is the whole state, so a tag is never asked for a
# third time and no release published before this existed is retro-fitted.
#
# Everything it needs comes from the API, so it keeps no file and no variable of its own.
set -euo pipefail

GH=${GH:-gh}
REPO=${REPO:-${GITHUB_REPOSITORY:-}}
# An hour after the release, and not longer than six hours: the tag run's own attempt has had its
# fifteen minutes in the queue by then, and an older release is one of the gaps that stays a gap.
MIN_AGE_MINUTES=${MIN_AGE_MINUTES:-60}
MAX_AGE_HOURS=${MAX_AGE_HOURS:-6}
NOW=${NOW:-$(date -u +%s)}
DRY_RUN=${DRY_RUN:-0}
REF=${REF:-main}

die() { echo "$*" >&2; exit 1; }
[ -n "$REPO" ] || die "no repository: set GITHUB_REPOSITORY or REPO"

# The list call carries the tag and when it published; whether the page has the pair is a second
# call per release, because `gh release list` has no assets field - the first live run of this
# script in the other repository died on exactly that ("Unknown JSON field: assets"), which is why
# the assets are read from the release itself.
releases=$("$GH" release list --repo "$REPO" --limit 20 \
  --json tagName,publishedAt --jq '.[] | [.tagName, .publishedAt] | @tsv')

asked=0
while IFS=$'\t' read -r tag published; do
  [ -n "${tag:-}" ] || continue
  age=$(( (NOW - $(date -u -d "$published" +%s)) / 60 ))
  if [ "$age" -lt "$MIN_AGE_MINUTES" ]; then
    echo "$tag: published $age minutes ago, too soon to ask again"
    continue
  fi
  if [ "$age" -gt $(( MAX_AGE_HOURS * 60 )) ]; then
    echo "$tag: published $age minutes ago, older than this job touches"
    continue
  fi
  macos_assets=$("$GH" release view "$tag" --repo "$REPO" --json assets \
    --jq '[.assets[].name | select(contains("macos"))] | length')
  if [ "${macos_assets:-0}" != "0" ]; then
    echo "$tag: the page already carries the pair"
    continue
  fi
  # The tag is in the macos job's name, not on the run: a dispatched run's head branch is the ref it
  # was dispatched from, which is main for every one of these, so counting by headBranch counted
  # nothing and the first dry run read "v0.1.15: 0 attempts already" for a tag that had one.
  total=0
  live=0
  runs=$("$GH" api "repos/$REPO/actions/workflows/macos.yml/runs?per_page=30" \
    --jq '.workflow_runs[] | "\(.id) \(.status)"')
  while read -r run_id run_status; do
    [ -n "${run_id:-}" ] || continue
    names=$("$GH" api "repos/$REPO/actions/runs/$run_id/jobs" --jq '[.jobs[].name] | join(",")' 2>/dev/null || echo "")
    case "$names" in
      *"$tag"*)
        total=$((total + 1))
        case "$run_status" in
          queued|in_progress|requested|waiting|pending) live=$((live + 1)) ;;
        esac
        ;;
    esac
  done <<< "$runs"
  if [ "$live" != "0" ]; then
    echo "$tag: $total attempt(s), one still waiting for a runner, leaving it"
    continue
  fi
  if [ "$total" != "1" ]; then
    echo "$tag: $total attempts already, leaving it"
    continue
  fi
  echo "$tag: published $age minutes ago, no macOS asset, one attempt so far: asking once more"
  if [ "$DRY_RUN" = "1" ]; then
    echo "would dispatch macos.yml for $tag"
  else
    "$GH" workflow run macos.yml --repo "$REPO" --ref "$REF" -f tag="$tag"
  fi
  asked=$((asked + 1))
done <<< "$releases"

echo "delayed attempts asked for: $asked"
