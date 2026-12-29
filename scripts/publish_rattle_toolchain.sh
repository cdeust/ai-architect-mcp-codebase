#!/usr/bin/env bash
# The publication of rattle-toolchain.yml: the compiler as a prerelease of its
# own, no release of the server (ADR-0059).
#
#   publish_rattle_toolchain.sh <tag> <folder with its files>
#
# Each step is one call of the API. After a silence of GitHub the job starts
# again (scripts/ci_silence.py) and does all of this once more: what the attempt
# before it left is a draft, which goes, or the public release, which is
# finished if it has these files. `gh release create` makes the same calls in
# one command, and deletes the release when the answer to the last one is lost,
# although GitHub had published it.
# source: https://github.com/cli/cli, v2.89.0, pkg/cmd/release/create/create.go,
# `cleanupDraftRelease` after `publishRelease`
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
asks=(python3 -I "$here/ci_start.py" "$here/ci_silence.py" gh api)
export TAG="${1:?a tag}"
files="${2:?a folder}"
releases="repos/$GITHUB_REPOSITORY/releases"
ours="$(cd "$files" && sha256sum -- * | sed 's/^/sha256:/' | LC_ALL=C sort)"

# source: https://docs.github.com/en/rest/releases/releases#list-releases, of
# which a draft is one, and its assets with their `digest`
held="$("${asks[@]}" "$releases?per_page=100" --paginate \
  --jq '.[] | select(.tag_name == env.TAG) | "\(if .draft then "draft" else "public" end) \(.id)"')"
mapfile -t held <<< "$held"
for release in "${held[@]}"; do
  [[ "$release" = "public "* ]] || continue
  there="$("${asks[@]}" "$releases/${release#* }" --jq '.assets[] | "\(.digest)  \(.name)"' | LC_ALL=C sort)"
  if [[ "$there" != "$ours" ]]; then
    echo "::error::$TAG is public with other files: a release is never changed" >&2
    exit 1
  fi
  echo "$TAG is public already, with these files"
  exit 0
done
for release in "${held[@]}"; do
  [[ -z "$release" ]] || "${asks[@]}" --method DELETE "$releases/${release#* }"
done

# source: https://docs.github.com/en/rest/releases/releases#create-a-release,
# and https://docs.github.com/en/rest/releases/assets#upload-a-release-asset
made="$("${asks[@]}" --method POST "$releases" --jq .id \
  -f tag_name="$TAG" -f target_commitish="$GITHUB_SHA" -F draft=true -F prerelease=true \
  -f name="Rattle compiler ${TAG##*-}" \
  -f body="The Rattle compiler (github.com/anthropics/rattle, Apache-2.0) built from its sources by run $GITHUB_RUN_ID. A tool of this repository's CI, not a release of the server.")"
for file in "$files"/*; do
  "${asks[@]}" --method POST "https://uploads.github.com/$releases/$made/assets?name=${file##*/}" --silent \
    -H "Content-Type: application/octet-stream" --input "$file"
done
# Installs follow releases/latest, which must stay a release of the server.
"${asks[@]}" --method PATCH "$releases/$made" --silent -F draft=false -f make_latest=false
echo "$TAG is published"
