#!/usr/bin/env bash
# Whether TAG releases the version of .claude-plugin/plugin.json: `v<version>`, or `v<version>-rc<n>` before it.
#
# release.yml asks it before it creates a release, and again before it publishes one (scripts/verify_staged_release.sh).
# TAG comes from the caller, which starts this at the top of the checkout.
set -euo pipefail

version=$(python3 -I -c 'import json; print(json.load(open(".claude-plugin/plugin.json"))["version"])')
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] \
  || { echo "plugin version $version is not stable SemVer" >&2; exit 1; }
if [ "$TAG" = "v$version" ]; then
  :
elif [[ "$TAG" =~ ^v([0-9]+\.[0-9]+\.[0-9]+)-rc[0-9]+$ ]] \
  && [ "${BASH_REMATCH[1]}" = "$version" ]; then
  :
else
  echo "tag $TAG does not match plugin version $version" >&2
  exit 1
fi
