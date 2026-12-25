#!/usr/bin/env bash
# The admission of rattle-toolchain.yml: which Rattle commit may be built, and
# the tag of its release (ADR-0059).
#
#   admit_rattle_toolchain.sh <commit>
#
# The commit comes from the owner, not from rattle-tools.json: a pull request
# that moves the pin needs the release first. GitHub also serves the commits of
# a repository's forks from the repository itself, so the commit must be on the
# main branch of the pinned source.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=scripts/lib/pinned-fetch.sh
source "$here/lib/pinned-fetch.sh"

refuse() {
  echo "::error::$1" >&2
  exit 1
}

commit="${1-}"
[[ "$commit" =~ ^[0-9a-f]{40}$ ]] || refuse "a full commit of Rattle is needed, not '$commit'"
source="$(pinned_value "$here/rattle-tools.json" rattle source)"
upstream="${source#https://github.com/}"
upstream="${upstream%.git}"

# source: https://docs.github.com/en/rest/commits/commits#compare-two-commits
# After a silence the job starts again (scripts/ci_silence.py).
asks=(python3 -I "$here/ci_start.py" "$here/ci_silence.py" gh api)
state="$("${asks[@]}" "repos/$upstream/compare/$commit...main" --jq .status)"
[[ "$state" = ahead || "$state" = identical ]] || refuse "$commit is not on the main branch of $upstream"

tag="rattle-toolchain-${commit:0:8}"
found="$("${asks[@]}" "repos/$GITHUB_REPOSITORY/git/matching-refs/tags/$tag" --jq length)"
[[ "$found" = 0 ]] || refuse "$tag exists already: a release is never changed. If its release was deleted, delete the tag too."
echo "tag=$tag"
